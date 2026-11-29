use std::process::Command;

#[cfg(target_os = "macos")]
pub fn speak(text: &str) -> bool {
    Command::new("say")
        .arg(text)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub fn speak(text: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let safe = text.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak('{}')",
        safe
    );
    Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script.as_str()])
        .creation_flags(0x08000000)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
pub fn speak(text: &str) -> bool {
    let tries: [(&str, Vec<&str>); 3] = [
        ("espeak-ng", vec![]),
        ("spd-say", vec!["-w"]),
        ("espeak", vec![]),
    ];
    for (bin, args) in tries.iter() {
        if let Ok(status) = Command::new(bin).args(args).arg(text).status() {
            if status.success() {
                return true;
            }
        }
    }
    false
}