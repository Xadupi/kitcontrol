//! Lancement de commandes : avec résultat (adb…) ou détachées (boutons d'action).

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

fn hide_console(_c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _c.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Lance `args` et attend au plus `timeout` (tue le processus au-delà).
pub fn run(args: &[&str], timeout: Duration) -> Output {
    let fail = |e: String| Output { ok: false, stdout: String::new(), stderr: e };
    let Some((prog, rest)) = args.split_first() else { return fail("commande vide".into()) };
    let mut cmd = Command::new(prog);
    cmd.args(rest).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_console(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(e.to_string()),
    };
    // Lecture en parallèle pour ne pas bloquer si la sortie est grosse
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t1 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let t2 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let status = match child.wait_timeout(timeout) {
        Ok(Some(st)) => Some(st),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    };
    Output {
        ok: status.map(|s| s.success()).unwrap_or(false),
        stdout: t1.join().unwrap_or_default(),
        stderr: t2.join().unwrap_or_default(),
    }
}

/// Lance une commande détachée du serveur (sans attendre).
pub fn spawn(args: &[String]) -> std::io::Result<()> {
    let (prog, rest) = args.split_first().ok_or_else(|| std::io::Error::other("commande vide"))?;
    let mut cmd = Command::new(prog);
    cmd.args(rest).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || child.wait()); // évite les processus zombies
    Ok(())
}

/// Chemin d'un exécutable voisin du nôtre (ex. kitcontrol-admin).
pub fn sibling_exe(name: &str) -> String {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(&file)))
        .filter(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or(file)
}
