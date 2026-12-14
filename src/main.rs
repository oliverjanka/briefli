use chrono::Local;
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const TEMPLATE_CONTENT: &str = include_str!("../ch-letter-template.typ");

#[derive(Deserialize, Default)]
struct Defaults {
    sender: Option<SenderProfiles>,
    location: Option<String>,
    lang: Option<String>,
    #[serde(rename = "address-position")]
    address_position: Option<String>,
}

#[derive(Deserialize, Default)]
struct SenderProfiles {
    private: Option<Sender>,
    work: Option<Sender>,
}

#[derive(Deserialize, Default, Clone)]
struct Sender {
    name: Option<String>,
    address: Option<String>,
    extra: Option<String>,
    location: Option<String>,
    #[serde(rename = "address-position")]
    address_position: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Profile {
    Private,
    Work,
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        print_help();
        return;
    }

    match args[1].as_str() {
        "new" => {
            if args.len() < 3 {
                eprintln!("Usage: briefli new [-w|--work] <subject>");
                std::process::exit(1);
            }

            let (profile, subject) = parse_new_args(&args[2..]);
            new_letter(&subject, profile);
        }
        "build" => build_all(),
        "preview" => {
            if args.len() < 3 {
                eprintln!("Usage: briefli preview <letter>");
                std::process::exit(1);
            }
            preview_letter(&args[2..].join(" "));
        }
        "list" => list_letters(),
        "init" => init_directory(),
        "help" | "--help" | "-h" => print_help(),
        "--version" | "-V" => println!("briefli {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            print_help();
            std::process::exit(1);
        }
    }
}

fn parse_new_args(args: &[String]) -> (Profile, String) {
    let mut profile = Profile::Private;
    let mut subject_parts = vec![];

    for arg in args {
        match arg.as_str() {
            "-w" | "--work" => profile = Profile::Work,
            "-p" | "--private" => profile = Profile::Private,
            _ => subject_parts.push(arg.clone()),
        }
    }

    (profile, subject_parts.join(" "))
}

fn print_help() {
    println!(
        r#"briefli - Swiss letter management CLI

USAGE:
    briefli <command> [args]

COMMANDS:
    new [flags] <subject>   Create a new letter (YYYY-MM-DD Subject.typ)
    build                   Compile all .typ files to PDF
    preview <letter>        Compile a letter to a temporary PDF and open it
    list                    List all letters
    init                    Initialize a new letters directory
    help                    Show this help

FLAGS (for 'new'):
    -p, --private    Use private address (default)
    -w, --work       Use work address

EXAMPLES:
    briefli init
    briefli new "Kündigung Mietvertrag"
    briefli new -w "Projektanfrage"
    briefli build
    briefli preview "2024-01-15 Kündigung Mietvertrag"
"#
    );
}

fn load_defaults() -> Defaults {
    fs::read_to_string("defaults.toml")
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

fn get_sender(defaults: &Defaults, profile: Profile) -> Option<Sender> {
    defaults.sender.as_ref().and_then(|profiles| match profile {
        Profile::Private => profiles.private.clone(),
        Profile::Work => profiles.work.clone(),
    })
}

fn init_directory() {
    // Create template file
    let template_path = Path::new("ch-letter-template.typ");
    if template_path.exists() {
        println!("ch-letter-template.typ already exists, skipping");
    } else {
        fs::write(template_path, TEMPLATE_CONTENT).expect("Failed to write template");
        println!("Created: ch-letter-template.typ");
    }

    // Create defaults file
    let defaults_path = Path::new("defaults.toml");
    if defaults_path.exists() {
        println!("defaults.toml already exists, skipping");
    } else {
        let defaults_content = r#"# Default values for new letters
# Edit these to match your details

# Default location for the date line
location = "Zürich"

# Default language (de, fr, it, en)
lang = "de"

# Address position: "left" or "right" (default: left)
address-position = "left"

[sender.private]
name = "Your Name"
address = "Street 123, 8000 Zürich"
# extra = "+41 79 123 45 67"  # Optional: phone, email, etc.
# location = "Zürich"  # Optional: override global location
# address-position = "left"  # Optional: override global position

[sender.work]
name = "Your Name"
address = "Company AG, Street 456, 8001 Zürich"
# extra = "your.email@company.ch"
# location = "Zürich"  # Optional: override global location
# address-position = "left"  # Optional: override global position
"#;
        fs::write(defaults_path, defaults_content).expect("Failed to write defaults");
        println!("Created: defaults.toml");
    }

    println!(
        "\n✓ Initialized! Edit defaults.toml with your details, then run: briefli new \"Subject\""
    );
}

/// Escapes a value for use inside a Typst string literal ("...").
fn typst_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Makes a subject safe to use as part of a file name on all platforms:
/// path separators, characters Windows forbids and control characters become
/// "-", and trailing spaces and dots (also rejected by Windows) are removed.
fn sanitize_filename(s: &str) -> String {
    let replaced: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    replaced
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_start()
        .to_string()
}

fn new_letter(name: &str, profile: Profile) {
    let file_subject = sanitize_filename(name);
    if file_subject.is_empty() {
        eprintln!("Error: subject must not be empty");
        eprintln!("Usage: briefli new [-w|--work] <subject>");
        std::process::exit(1);
    }

    // Check if template exists
    if !Path::new("ch-letter-template.typ").exists() {
        eprintln!("Error: ch-letter-template.typ not found");
        eprintln!("Run 'briefli init' to create it");
        std::process::exit(1);
    }

    let defaults = load_defaults();
    let date = Local::now().format("%Y-%m-%d").to_string();
    let display_date = Local::now().format("%d.%m.%Y").to_string();
    let filename = format!("{} {}.typ", date, file_subject);

    if Path::new(&filename).exists() {
        eprintln!("Error: {} already exists", filename);
        std::process::exit(1);
    }

    let lang = defaults.lang.clone().unwrap_or_else(|| "de".to_string());
    let sender = get_sender(&defaults, profile);

    // Use profile-specific location if set, otherwise fall back to global location
    let location = sender
        .as_ref()
        .and_then(|s| s.location.clone())
        .or_else(|| defaults.location.clone())
        .unwrap_or_else(|| "Zürich".to_string());

    // Use profile-specific address-position if set, otherwise fall back to global (default: left)
    let address_position = sender
        .as_ref()
        .and_then(|s| s.address_position.clone())
        .or_else(|| defaults.address_position.clone())
        .unwrap_or_else(|| "left".to_string());

    // Build sender block
    let sender_block = if let Some(s) = &sender {
        let mut parts = vec![];
        if let Some(name) = &s.name {
            parts.push(format!("    name: \"{}\",", typst_escape(name)));
        }
        if let Some(addr) = &s.address {
            parts.push(format!("    address: \"{}\",", typst_escape(addr)));
        }
        if let Some(extra) = &s.extra {
            parts.push(format!("    extra: \"{}\",", typst_escape(extra)));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("  sender: (\n{}\n  ),\n", parts.join("\n"))
        }
    } else {
        String::new()
    };

    // Get sender name for signature
    let sender_name = sender
        .as_ref()
        .and_then(|s| s.name.clone())
        .unwrap_or_default();

    let content = format!(
        r#"#import "ch-letter-template.typ": ch-letter

#set text(lang: "{lang}")

#show: ch-letter.with(
{sender_block}
  recipient: "",

  location: "{location}",
  date: "{display_date}",
  subject: "{subject}",
  address-position: "{address_position}",
)

Sehr geehrte Damen und Herren



Freundliche Grüsse

#v(1.5cm)
{sender_name}
"#,
        lang = typst_escape(&lang),
        sender_block = sender_block,
        location = typst_escape(&location),
        display_date = display_date,
        subject = typst_escape(name),
        address_position = typst_escape(&address_position),
        sender_name = sender_name,
    );

    fs::write(&filename, content).expect("Failed to write file");
    let profile_name = match profile {
        Profile::Private => "private",
        Profile::Work => "work",
    };
    println!("Created: {} ({})", filename, profile_name);
}

fn build_all() {
    let entries = match fs::read_dir(".") {
        Ok(e) => e,
        Err(e) => {
            eprintln!("Error reading directory: {}", e);
            return;
        }
    };

    let mut count = 0;
    let mut skipped = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map_or(false, |e| e == "typ") {
            let name = path.file_name().unwrap().to_string_lossy();
            // Skip template files
            if name.ends_with("-template.typ") {
                continue;
            }
            // Skip if PDF already exists
            let pdf_path = path.with_extension("pdf");
            if pdf_path.exists() {
                skipped += 1;
                continue;
            }
            compile_typ(&path.to_string_lossy());
            count += 1;
        }
    }

    if count == 0 && skipped == 0 {
        println!("No .typ files to compile");
    } else if count == 0 {
        println!("Nothing to build ({} already have PDFs)", skipped);
    } else {
        println!("\nCompiled {} letter(s), {} skipped", count, skipped);
    }
}

/// Compiles a single letter into a temporary PDF and opens it in the
/// platform's PDF viewer (Preview on macOS), without touching the letters
/// directory. Accepts the file name with or without the .typ extension.
fn preview_letter(name: &str) {
    let path = [name.to_string(), format!("{}.typ", name)]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "typ"));
    let Some(path) = path else {
        eprintln!("Error: letter not found: {}", name);
        eprintln!("Run 'briefli list' to see all letters");
        std::process::exit(1);
    };

    let out_dir = env::temp_dir().join("briefli-preview");
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("Error: cannot create {}: {}", out_dir.display(), e);
        std::process::exit(1);
    }
    let stem = path.file_stem().unwrap_or_default();
    let pdf = out_dir.join(stem).with_extension("pdf");

    match Command::new("typst")
        .arg("compile")
        .arg(&path)
        .arg(&pdf)
        .status()
    {
        Ok(s) if s.success() => {}
        Ok(_) => std::process::exit(1), // typst already printed the error
        Err(e) => {
            eprintln!("Failed to run typst: {}", e);
            eprintln!("Make sure typst is installed and in your PATH");
            std::process::exit(1);
        }
    }

    let mut viewer = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.args(["-a", "Preview"]);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        Command::new("xdg-open")
    };
    match viewer.arg(&pdf).status() {
        Ok(s) if s.success() => println!("Opened preview: {}", pdf.display()),
        _ => {
            eprintln!("Could not open a PDF viewer. The preview is at:");
            eprintln!("  {}", pdf.display());
            std::process::exit(1);
        }
    }
}

fn compile_typ(path: &str) {
    print!("Compiling {}... ", path);

    let status = Command::new("typst").args(["compile", path]).status();

    match status {
        Ok(s) if s.success() => println!("✓"),
        Ok(s) => {
            println!("✗");
            if let Some(code) = s.code() {
                eprintln!("  typst exited with code {}", code);
            }
        }
        Err(e) => {
            println!("✗");
            eprintln!("  Failed to run typst: {}", e);
            eprintln!("  Make sure typst is installed and in your PATH");
        }
    }
}

fn list_letters() {
    let mut letters: Vec<String> = fs::read_dir(".")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().map_or(false, |e| e == "typ") {
                let name = path.file_name()?.to_string_lossy().to_string();
                if !name.ends_with("-template.typ") {
                    return Some(name);
                }
            }
            None
        })
        .collect();

    letters.sort();

    if letters.is_empty() {
        println!("No letters found");
        return;
    }

    println!("Letters:\n");
    for letter in letters {
        let pdf = letter.replace(".typ", ".pdf");
        let has_pdf = Path::new(&pdf).exists();
        let status = if has_pdf { "✓" } else { "○" };
        println!("  {} {}", status, letter.replace(".typ", ""));
    }
    println!("\n  ✓ = PDF exists  ○ = needs build");
}

#[cfg(test)]
mod tests {
    use super::{sanitize_filename, typst_escape};

    #[test]
    fn sanitizes_file_names() {
        assert_eq!(
            sanitize_filename("Kündigung Mietvertrag"),
            "Kündigung Mietvertrag"
        );
        assert_eq!(sanitize_filename("Offerte 3/2026"), "Offerte 3-2026");
        assert_eq!(sanitize_filename(r#"a\b:c*d?"e"<f>|g"#), "a-b-c-d--e--f--g");
        assert_eq!(sanitize_filename("Zeile\nzwei"), "Zeile-zwei");
        assert_eq!(sanitize_filename("  Betreff. . "), "Betreff");
        assert_eq!(sanitize_filename(" ... "), "");
        assert_eq!(sanitize_filename(""), "");
    }

    #[test]
    fn escapes_typst_string_specials() {
        assert_eq!(typst_escape("Zürich"), "Zürich");
        assert_eq!(typst_escape(r#"Offerte "X""#), r#"Offerte \"X\""#);
        assert_eq!(typst_escape(r"C:\temp"), r"C:\\temp");
        assert_eq!(typst_escape("a\nb"), r"a\nb");
    }
}
