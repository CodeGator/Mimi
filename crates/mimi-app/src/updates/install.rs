//! Installing a downloaded update. A running program cannot be replaced, so a copy of Mimi in the
//! temporary files (the "helper") does it: it waits for the app to close, runs the installer with
//! only its progress bar, and starts Mimi again, telling it how it went. The vault is locked before
//! the app closes, and nothing about it passes to the helper.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::download::{self, Ready};

/// The argument that makes Mimi the helper; the job file follows it.
pub(crate) const INSTALL: &str = "--install-update";
/// The argument Mimi is started with afterwards; the report follows it.
pub(crate) const AFTER: &str = "--after-update";

/// The files of an update, in its folder with the installer.
pub(super) const HELPER: &str = "mimi-update.exe";
pub(super) const JOB: &str = "job.json";
pub(super) const REPORT: &str = "report.json";
pub(super) const LOG: &str = "install.log";

/// What Mimi is called as a running program.
const PROGRAM: &str = "mimi.exe";
/// The longest the helper waits for the app to close.
const CLOSING: Duration = Duration::from_secs(120);
/// How old an update's folder is before another start deletes it.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

/// What the helper is to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Job {
    pub version: String,
    pub installer: PathBuf,
    pub sha256: String,
    /// The program to start again.
    pub app: PathBuf,
    /// The running app, which has to close first.
    pub pid: u32,
}

/// How the installing went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Outcome {
    Installed,
    /// Installed, but Windows has to restart to finish.
    RestartNeeded,
    Cancelled,
    /// Why not.
    Failed(String),
}

/// What the helper tells the app it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub version: String,
    pub outcome: Outcome,
    /// The installer's own account of it.
    pub log: PathBuf,
}

/// A command that does not open a console window.
fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW.
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Whether the program running is the installed one, which an installer can replace. A portable or
/// development copy is not.
pub(crate) fn installed_here() -> bool {
    let Ok(program) = std::env::current_exe() else {
        return false;
    };
    install_folder().is_some_and(|folder| is_installed(&program, &folder))
}

/// Where the installer last put Mimi, which it writes to the registry (`installer/mimi.wxs`).
#[cfg(windows)]
fn install_folder() -> Option<PathBuf> {
    windows_registry::LOCAL_MACHINE
        .open(r"Software\CodeGator\Mimi")
        .and_then(|key| key.get_string("InstallFolder"))
        .ok()
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
}

#[cfg(not(windows))]
fn install_folder() -> Option<PathBuf> {
    None
}

/// Whether `program` is the one the installer put in `folder`.
fn is_installed(program: &Path, folder: &Path) -> bool {
    mimi_core::config::same_directory(program, &folder.join(PROGRAM))
}

/// A program that comes with Windows.
fn system_program(name: &str) -> std::io::Result<PathBuf> {
    let system = std::env::var_os("SystemRoot")
        .ok_or_else(|| std::io::Error::other("Windows' folder is not known"))?;
    Ok(PathBuf::from(system).join("System32").join(name))
}

/// The ids of the processes in what `tasklist /FO CSV /NH` printed. Lines of other kinds (it says so
/// when there is none) are passed over.
fn process_ids(listed: &str) -> Vec<u32> {
    listed
        .lines()
        .filter(|line| line.starts_with('"'))
        .filter_map(|line| line.split("\",\"").nth(1)?.parse().ok())
        .collect()
}

/// The processes `tasklist` finds with `filter`.
fn listed(filter: &str) -> Result<Vec<u32>, String> {
    let output = command(system_program("tasklist.exe").map_err(|e| e.to_string())?)
        .args(["/FO", "CSV", "/NH", "/FI", filter])
        .output()
        .map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        Ok(process_ids(&said))
    } else {
        Err(said)
    }
}

/// Whether another copy of Mimi is running (perhaps for another user of this computer).
///
/// # Errors
///
/// If Windows cannot be asked.
pub(crate) fn others_running() -> Result<bool, String> {
    let ours = std::process::id();
    let running = listed(&format!("IMAGENAME eq {PROGRAM}"))?;
    Ok(running.iter().any(|&id| id != ours))
}

fn write(path: &Path, what: &impl Serialize) -> std::io::Result<()> {
    std::fs::write(
        path,
        serde_json::to_vec(what).map_err(std::io::Error::other)?,
    )
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Put the helper beside the downloaded installer, with its job. Gives the helper and the job file.
///
/// # Errors
///
/// If the files cannot be written.
pub(crate) fn prepare(ready: &Ready) -> std::io::Result<(PathBuf, PathBuf)> {
    let app = std::env::current_exe()?;
    let helper = ready.folder.join(HELPER);
    std::fs::copy(&app, &helper)?;
    let job = ready.folder.join(JOB);
    write(
        &job,
        &Job {
            version: ready.version.clone(),
            installer: ready.installer.clone(),
            sha256: ready.sha256.clone(),
            app,
            pid: std::process::id(),
        },
    )?;
    Ok((helper, job))
}

/// Start the helper, which goes on after the app has closed.
///
/// # Errors
///
/// If it cannot be started.
pub(crate) fn launch(helper: &Path, job: &Path) -> std::io::Result<()> {
    command(helper)
        .arg(INSTALL)
        .arg(job)
        // Not the update's folder, which could then not be deleted.
        .current_dir(std::env::temp_dir())
        .spawn()
        .map(drop)
}

/// What the installer's exit code means.
fn outcome_of(code: Option<i32>) -> Outcome {
    match code {
        Some(0) => Outcome::Installed,
        // ERROR_SUCCESS_REBOOT_REQUIRED.
        Some(3010) => Outcome::RestartNeeded,
        // ERROR_INSTALL_USEREXIT.
        Some(1602) => Outcome::Cancelled,
        // ERROR_INSTALL_ALREADY_RUNNING.
        Some(1618) => Outcome::Failed(
            "Windows is installing something else. Try again when it has finished.".into(),
        ),
        Some(code) => Outcome::Failed(format!(
            "The installer stopped with error {code}. This also happens when the \
             administrator's permission is not given."
        )),
        None => Outcome::Failed("The installer was stopped.".into()),
    }
}

/// Open `path` for reading so that no one can change or replace it while it is held.
fn hold(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ, and nothing else.
        options.share_mode(1);
    }
    options.open(path)
}

/// Run the installer of `job`, if it is still the file that was checked. `run` is given the
/// installer and the log, and gives the exit code.
fn install(
    job: &Job,
    log: &Path,
    others: impl FnOnce() -> Result<bool, String>,
    run: impl FnOnce(&Path, &Path) -> std::io::Result<Option<i32>>,
) -> Outcome {
    let failed = Outcome::Failed;
    match others() {
        Ok(false) => {}
        Ok(true) => return failed("Another copy of Mimi was running.".into()),
        Err(e) => return failed(format!("Windows could not list what is running: {e}")),
    }
    // Held until the installer has finished with it.
    let held = hold(&job.installer);
    let sum = held.as_ref().ok().map(download::sha256_of);
    match sum {
        Some(Ok(sum)) if sum == job.sha256 => {}
        Some(Ok(_)) => return failed("The installer was changed after it was checked.".into()),
        _ => return failed("The downloaded installer could not be read.".into()),
    }
    match run(&job.installer, log) {
        Ok(code) => outcome_of(code),
        Err(e) => failed(format!("The installer could not be started: {e}")),
    }
}

/// Windows' installer, with its progress bar and no questions of its own. It asks for an
/// administrator's permission itself.
fn run_installer(installer: &Path, log: &Path) -> std::io::Result<Option<i32>> {
    let status = command(system_program("msiexec.exe")?)
        .arg("/i")
        .arg(installer)
        .args(["/passive", "/norestart", "/l*v"])
        .arg(log)
        .status()?;
    Ok(status.code())
}

/// Wait for the process `pid` to end. False if it is still there after [`CLOSING`].
fn wait_until_gone(pid: u32) -> bool {
    let started = Instant::now();
    loop {
        // If Windows cannot be asked, the installer will find out.
        match listed(&format!("PID eq {pid}")) {
            Ok(found) if found.contains(&pid) => {}
            _ => return true,
        }
        if started.elapsed() > CLOSING {
            return false;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// The helper's whole work.
pub(crate) fn run_helper(job_file: &Path) {
    let (Some(job), Some(folder)) = (read::<Job>(job_file), job_file.parent()) else {
        return;
    };
    // An app that does not close is left alone: nothing is installed.
    if !wait_until_gone(job.pid) {
        return;
    }
    let log = folder.join(LOG);
    let outcome = install(&job, &log, others_running, run_installer);
    let report = folder.join(REPORT);
    let told = write(
        &report,
        &Report {
            version: job.version,
            outcome,
            log,
        },
    );
    let mut again = Command::new(&job.app);
    if let Some(home) = job.app.parent() {
        again.current_dir(home);
    }
    if told.is_ok() {
        again.arg(AFTER).arg(&report);
    }
    if let Err(e) = again.spawn() {
        rfd::MessageDialog::new()
            .set_title("Mimi update")
            .set_description(format!(
                "Mimi could not be started again.\n\n{}\n\n{e}",
                job.app.display()
            ))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

/// Whether `folder` is one made for an update.
fn is_update_folder(folder: &Path) -> bool {
    folder
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(download::FOLDER))
        && folder
            .parent()
            .is_some_and(|p| mimi_core::config::same_directory(p, &std::env::temp_dir()))
}

/// Read the report the helper left, once. The update's files are deleted a little later, when the
/// helper has ended; the log is kept unless all went well.
pub(crate) fn take_report(path: &Path) -> Option<Report> {
    let report: Report = read(path)?;
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent().filter(|f| is_update_folder(f)) {
        let (folder, well) = (folder.to_path_buf(), report.outcome == Outcome::Installed);
        std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(Duration::from_secs(1));
                if well {
                    download::discard(&folder);
                    if !folder.exists() {
                        break;
                    }
                } else {
                    let helper = folder.join(HELPER);
                    let _ = std::fs::remove_file(folder.join(JOB));
                    if let Ok(entries) = std::fs::read_dir(&folder) {
                        for entry in entries.flatten() {
                            if entry.path().extension().is_some_and(|e| e == "msi") {
                                let _ = std::fs::remove_file(entry.path());
                            }
                        }
                    }
                    if std::fs::remove_file(&helper).is_ok() || !helper.exists() {
                        break;
                    }
                }
            }
        });
    }
    Some(report)
}

/// Delete what earlier updates left in the temporary files, once it is old enough that no update can
/// still be using it.
pub(crate) fn tidy() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .is_some_and(|age| age > STALE);
        let path = entry.path();
        if old && is_update_folder(&path) && entry.file_type().is_ok_and(|t| t.is_dir()) {
            download::discard(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mimi-install-test-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn job(dir: &Path, bytes: &[u8]) -> Job {
        let installer = dir.join("Mimi-9.1.0-x64.msi");
        std::fs::write(&installer, bytes).unwrap();
        Job {
            version: "9.1.0".into(),
            installer,
            sha256: download::sha256_of(bytes).unwrap(),
            app: dir.join("mimi.exe"),
            pid: 1,
        }
    }

    #[test]
    fn only_the_installed_program_is_updated() {
        let folder = Path::new(r"C:\Program Files\Mimi");
        assert!(is_installed(&folder.join("mimi.exe"), folder));
        assert!(is_installed(
            Path::new(r"c:\program files\mimi\MIMI.EXE"),
            folder
        ));
        assert!(!is_installed(
            Path::new(r"C:\Users\a\Downloads\mimi.exe"),
            folder
        ));
        assert!(!is_installed(&folder.join("other.exe"), folder));
    }

    #[test]
    fn processes_are_read_from_tasklist() {
        let said = "\"mimi.exe\",\"4242\",\"Console\",\"1\",\"60,000 K\"\r\n\
                    INFO: No tasks are running which match the specified criteria.\r\n";
        assert_eq!(process_ids(said), vec![4242]);
        assert!(process_ids("INFO: No tasks").is_empty());
    }

    #[test]
    fn the_installers_answer_is_understood() {
        assert_eq!(outcome_of(Some(0)), Outcome::Installed);
        assert_eq!(outcome_of(Some(3010)), Outcome::RestartNeeded);
        assert_eq!(outcome_of(Some(1602)), Outcome::Cancelled);
        assert!(matches!(outcome_of(Some(1603)), Outcome::Failed(_)));
        assert!(matches!(outcome_of(None), Outcome::Failed(_)));
    }

    #[test]
    fn the_installer_runs_only_if_it_is_the_one_checked_and_nothing_else_is_running() {
        let dir = scratch("run");
        let log = dir.join("log");
        let good = job(&dir, b"installer");
        let ran = std::cell::Cell::new(false);
        let run = |_: &Path, _: &Path| {
            ran.set(true);
            Ok(Some(0))
        };
        assert_eq!(install(&good, &log, || Ok(false), run), Outcome::Installed);
        assert!(ran.get());

        // Another copy is running.
        ran.set(false);
        let other = install(&good, &log, || Ok(true), |_, _| panic!("ran"));
        assert!(matches!(other, Outcome::Failed(why) if why.contains("Another copy")));

        // Windows cannot say what is running.
        let unknown = install(&good, &log, || Err("no".into()), |_, _| panic!("ran"));
        assert!(matches!(unknown, Outcome::Failed(_)));

        // The file changed after it was checked.
        std::fs::write(&good.installer, b"swapped").unwrap();
        let changed = install(&good, &log, || Ok(false), |_, _| panic!("ran"));
        assert!(matches!(changed, Outcome::Failed(why) if why.contains("changed")));

        // The file is gone.
        std::fs::remove_file(&good.installer).unwrap();
        let gone = install(&good, &log, || Ok(false), |_, _| panic!("ran"));
        assert!(matches!(gone, Outcome::Failed(_)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_job_and_the_report_survive_their_files_and_a_report_is_read_once() {
        let dir = scratch("files");
        let j = job(&dir, b"x");
        write(&dir.join(JOB), &j).unwrap();
        assert_eq!(read::<Job>(&dir.join(JOB)), Some(j));
        let report = Report {
            version: "9.1.0".into(),
            outcome: Outcome::Cancelled,
            log: dir.join(LOG),
        };
        let path = dir.join(REPORT);
        write(&path, &report).unwrap();
        assert_eq!(take_report(&path), Some(report));
        assert_eq!(take_report(&path), None, "read once");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
