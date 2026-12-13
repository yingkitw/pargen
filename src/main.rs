use anyhow::Result;
use clap::{Parser, Subcommand};
use pargen::Diagnostic;
use std::path::PathBuf;
use std::process::ExitCode;
use tracing::{info, debug, warn};

#[derive(Parser)]
#[command(name = "pargen")]
#[command(about = "A parser generator using ANTLR grammar syntax")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Generate {
        #[arg(short, long, help = "Path to the .g4 grammar file")]
        grammar: PathBuf,

        #[arg(short, long, help = "Target language(s): comma-separated list or 'all' (rust, go, typescript, python, java, c, cpp, treesitter)")]
        lang: String,

        #[arg(short, long, help = "Output directory", default_value = ".")]
        output: PathBuf,

        #[arg(long = "lib", help = "Directory to search for imported grammars (repeatable)")]
        libs: Vec<PathBuf>,
    },
    Init {
        #[arg(short, long, help = "Name of the grammar")]
        name: String,

        #[arg(short, long, help = "Output directory", default_value = ".")]
        output: PathBuf,
    },
    Parse {
        #[arg(short, long, help = "Path to the .g4 grammar file")]
        grammar: PathBuf,

        #[arg(short, long, help = "Input text to parse")]
        input: Option<String>,

        #[arg(short, long, help = "Read input from this file instead of --input")]
        file: Option<PathBuf>,

        #[arg(long, help = "Output format (tree, tokens, json)", default_value = "tree")]
        format: String,

        #[arg(long, help = "Target language for the parse driver (rust, python)", default_value = "rust")]
        lang: String,

        #[arg(long = "lib", help = "Directory to search for imported grammars (repeatable)")]
        libs: Vec<PathBuf>,
    },
    Check {
        #[arg(short, long, help = "Path to the .g4 grammar file")]
        grammar: PathBuf,

        #[arg(long = "lib", help = "Directory to search for imported grammars (repeatable)")]
        libs: Vec<PathBuf>,
    },
    Visualize {
        #[arg(short, long, help = "Path to the .g4 grammar file")]
        grammar: PathBuf,

        #[arg(short, long, help = "Output directory", default_value = ".")]
        output: PathBuf,

        #[arg(long = "lib", help = "Directory to search for imported grammars (repeatable)")]
        libs: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    tracing_subscriber::fmt::init();

    let cli = Cli::parse();

    match run(cli) {
        Ok(exit_code) => exit_code,
        Err(e) => {
            eprintln!("error: {}", e);
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Commands::Generate {
            grammar,
            lang,
            output,
            libs,
        } => {
            let (grammar_ast, had_errors) = load_grammar(&grammar, &libs)?;
            let langs = resolve_langs(&lang)?;
            let processed = pargen::ProcessedGrammar::process(grammar_ast)?;
            let output_path = output.as_path();
            for l in &langs {
                pargen::codegen::generate_output(&processed, l, output_path)?;
            }
            info!("Generated {} parser(s) ({}) in {}", langs.len(), langs.join(", "), output.display());
            Ok(exit_code_for(had_errors))
        }
        Commands::Init { name, output } => {
            let grammar_content = format!(
r#"grammar {name};

// Lexer rules
WS: [ \t\r\n]+ -> skip;

// Parser rules
start: EOF;
"#
            );
            let output_dir = output;
            std::fs::create_dir_all(&output_dir)?;
            let grammar_file = output_dir.join(format!("{}.g4", name));
            std::fs::write(&grammar_file, &grammar_content)?;
            info!("Created grammar file: {}", grammar_file.display());
            Ok(ExitCode::from(0))
        }
        Commands::Parse {
            grammar,
            input,
            file,
            format,
            lang,
            libs,
        } => {
            let input_text = match (&input, &file) {
                (Some(_), Some(_)) => {
                    anyhow::bail!("--input and --file are mutually exclusive");
                }
                (None, None) => anyhow::bail!("provide --input <text> or --file <path>"),
                (Some(t), None) => t.clone(),
                (None, Some(p)) => std::fs::read_to_string(p)?,
            };
            run_parse(&grammar, &input_text, &format, &lang, &libs)
        }
        Commands::Check { grammar, libs } => {
            let (grammar_ast, had_errors) = load_grammar(&grammar, &libs)?;
            info!("Grammar '{}' parsed (with possible recovery)", grammar_ast.name);
            info!("  Lexer rules: {}", grammar_ast.lexer_rules().len());
            info!("  Parser rules: {}", grammar_ast.parser_rules().len());
            let preds = grammar_ast.predicates();
            if preds.is_empty() {
                info!("  Semantic predicates: 0");
            } else {
                info!("  Semantic predicates: {}", preds.len());
                for p in &preds {
                    info!(
                        "    - {}[alt {}].{} = {{ {} }}?",
                        p.rule_name, p.alternative_index, p.element_index, p.source
                    );
                }
            }
            let channels = grammar_ast.channels();
            if channels.is_empty() {
                info!("  Lexer channels: 0");
            } else {
                info!("  Lexer channels: {} (routing not emitted by codegen yet)", channels.len());
                for ch in &channels {
                    if ch.assigned_rules.is_empty() {
                        info!("    - {} (no rules)", ch.name);
                    } else {
                        info!("    - {} ← {}", ch.name, ch.assigned_rules.join(", "));
                    }
                }
            }
            for rule in &grammar_ast.rules {
                let kind = if rule.is_lexer_rule() { "lexer" } else { "parser" };
                let skip = if rule.is_skip() { " (skip)" } else { "" };
                debug!("  [{}] {}{} ({} alternatives)", kind, rule.name, skip, rule.alternatives.len());
            }
            Ok(exit_code_for(had_errors))
        }
        Commands::Visualize {
            grammar,
            output,
            libs,
        } => {
            let (grammar_ast, had_errors) = load_grammar(&grammar, &libs)?;
            let processed = pargen::ProcessedGrammar::process(grammar_ast)?;
            let html = pargen::html_doc::generate(&processed);
            std::fs::create_dir_all(&output)?;
            let out_path = output.join(format!(
                "{}_docs.html",
                processed.grammar.name.to_lowercase()
            ));
            std::fs::write(&out_path, html)?;
            info!("Wrote grammar docs: {}", out_path.display());
            Ok(exit_code_for(had_errors))
        }
    }
}

/// Expand the `-l/--lang` spec: comma-separated names, or `all` for every
/// supported target. Unknown names fail fast with the supported list.
fn resolve_langs(spec: &str) -> Result<Vec<String>> {
    let mut langs: Vec<String> = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if p == "all" {
            langs.extend(pargen::codegen::SUPPORTED_LANGUAGES.iter().map(|s| s.to_string()));
        } else {
            // Validate now so a typo fails before any file is written.
            pargen::codegen::get_generator(p)?;
            langs.push(p.to_string());
        }
    }
    let mut seen = std::collections::HashSet::new();
    langs.retain(|l| seen.insert(l.clone()));
    if langs.is_empty() {
        anyhow::bail!("no target languages specified (use a name, a comma list, or 'all')");
    }
    Ok(langs)
}

/// Read a `.g4` file, recover from diagnostics, and resolve `import` /
/// `tokenVocab` dependencies relative to the grammar's directory.
/// Returns the grammar plus whether any error-severity diagnostics were
/// printed (callers map that to a non-zero exit code).
fn load_grammar(grammar: &std::path::Path, libs: &[PathBuf]) -> Result<(pargen::Grammar, bool)> {
    let grammar_path = grammar.to_string_lossy().to_string();
    let source = std::fs::read_to_string(&grammar_path)?;
    let (grammar_ast, diagnostics) = pargen::parse_grammar_source_detailed(&source);
    let had_errors = print_diagnostics(&diagnostics);
    let mut grammar_ast = match grammar_ast {
        Some(g) => g,
        None => anyhow::bail!("Grammar could not be recovered; see diagnostics above"),
    };
    if !grammar_ast.imports.is_empty() || grammar_ast.options.contains_key("tokenVocab") {
        let base = std::path::Path::new(&grammar_path)
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));
        pargen::resolve_grammar_deps_with_libs(&mut grammar_ast, base, libs)?;
    }
    Ok((grammar_ast, had_errors))
}

/// `pargen parse`: generate a parser for the grammar into a temp dir and
/// run a small driver on the input. `rust` compiles the generated parser
/// with `rustc`; `python` runs it under `python3` (no compile step).
fn run_parse(
    grammar: &std::path::Path,
    input: &str,
    format: &str,
    lang: &str,
    libs: &[PathBuf],
) -> Result<ExitCode> {
    if !matches!(format, "tree" | "tokens" | "json") {
        anyhow::bail!("unsupported format '{format}' (expected: tree, tokens, json)");
    }
    let (grammar_ast, _) = load_grammar(grammar, libs)?;

    let work = std::env::temp_dir().join(format!("pargen-parse-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let result = match lang {
        "rust" => {
            rustc_available()?;
            run_parse_rust(&work, &grammar_ast, input, format)
        }
        "python" => {
            python3_available()?;
            run_parse_python(&work, &grammar_ast, input, format)
        }
        other => anyhow::bail!(
            "`pargen parse --lang {other}` is not supported yet (rust, python)"
        ),
    };
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn run_parse_rust(
    work: &std::path::Path,
    grammar_ast: &pargen::Grammar,
    input: &str,
    format: &str,
) -> Result<ExitCode> {
    pargen::generate(grammar_ast.clone(), "rust", work.to_str().expect("tempdir path is valid UTF-8"))?;

    let module = format!("{}_parser", grammar_ast.name.to_lowercase());
    let driver = match format {
        "tokens" => format!(
            r#"mod {module};
fn main() {{
    let input = std::env::args().nth(1).expect("usage: <input>");
    let mut lx = {module}::{Name}Lexer::new(&input);
    match lx.tokenize() {{
        Ok(tokens) => {{
            for t in tokens {{
                println!("{{}} {{:?}} @{{}}:{{}}", t.kind, t.text, t.line, t.col);
            }}
        }}
        Err(e) => {{ eprintln!("lex error: {{}}", e); std::process::exit(1); }}
    }}
}}
"#,
            module = module,
            Name = grammar_ast.name,
        ),
        "json" => format!(
            r#"mod {module};
fn main() {{
    let input = std::env::args().nth(1).expect("usage: <input>");
    match {module}::parse_input(&input) {{
        Ok(tree) => println!("{{}}", tree.to_json()),
        Err(e) => {{ eprintln!("parse error: {{}}", e); std::process::exit(1); }}
    }}
}}
"#,
            module = module,
        ),
        _ => format!(
            r#"mod {module};
fn main() {{
    let input = std::env::args().nth(1).expect("usage: <input>");
    match {module}::parse_input(&input) {{
        Ok(tree) => println!("{{:#?}}", tree),
        Err(e) => {{ eprintln!("parse error: {{}}", e); std::process::exit(1); }}
    }}
}}
"#,
            module = module,
        ),
    };
    let driver_path = work.join("driver.rs");
    std::fs::write(&driver_path, driver)?;

    let bin = work.join("pargen-parse-bin");
    let status = std::process::Command::new("rustc")
        .args(["--edition", "2021", "-A", "warnings"])
        .arg(&driver_path)
        .arg("-o")
        .arg(&bin)
        .status()?;
    if !status.success() {
        anyhow::bail!("rustc failed to compile the generated parser");
    }

    let status = std::process::Command::new(&bin).arg(input).status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn rustc_available() -> Result<()> {
    let ok = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        anyhow::bail!("`pargen parse --lang rust` requires `rustc` on PATH (it compiles the generated Rust parser)");
    }
    Ok(())
}

fn python3_available() -> Result<()> {
    let ok = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        anyhow::bail!("`pargen parse --lang python` requires `python3` on PATH");
    }
    Ok(())
}

/// `pargen parse --lang python`: generate the Python parser into the
/// work dir and run a driver script that discovers the module, lexer
/// class, and `parse_*` entry point by name convention.
fn run_parse_python(
    work: &std::path::Path,
    grammar_ast: &pargen::Grammar,
    input: &str,
    format: &str,
) -> Result<ExitCode> {
    pargen::generate(grammar_ast.clone(), "python", work.to_str().expect("tempdir path is valid UTF-8"))?;

    let driver = python_driver(work, format);
    let driver_path = work.join("driver.py");
    std::fs::write(&driver_path, driver)?;

    let status = std::process::Command::new("python3")
        .arg(&driver_path)
        .arg(input)
        .status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Emit the Python driver. Module/lexer/parse-fn names are discovered at
/// runtime so grammar-name casing rules stay in one place (the generated
/// file).
fn python_driver(work: &std::path::Path, format: &str) -> String {
    let work_lit = work.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let body = match format {
        "tokens" => r#"
toks = lexer_cls(inp).tokenize()
for t in toks:
    print(t.kind.name, t.text, "@%d:%d" % (t.line, t.col))
"#,
        "json" => r#"
def node_json(n):
    if n.text is not None or n.token_kind is not None:
        return {"token": n.token_kind.name if n.token_kind is not None else n.kind, "text": n.text}
    return {"rule": n.kind, "children": [node_json(c) for c in n.children]}
print(json.dumps(node_json(parse_fn(inp))))
"#,
        _ => r#"
def show(n, d=0):
    label = n.kind + (" '%s'" % n.text if n.text else "")
    print("  " * d + label)
    for c in n.children:
        show(c, d + 1)
show(parse_fn(inp))
"#,
    };
    let body_indented = body
        .lines()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("    {}", l)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"import importlib, json, os, sys
sys.path.insert(0, r"{work}")
mod_name = next(f[:-3] for f in os.listdir(r"{work}") if f.endswith("_parser.py"))
m = importlib.import_module(mod_name)
lexer_cls = next(getattr(m, n) for n in dir(m) if n.endswith("Lexer"))
parse_fn = next(getattr(m, n) for n in dir(m) if n.startswith("parse_") and n != "parse_input")
inp = sys.argv[1]
try:
{body}
except Exception as e:
    print("parse error: %s" % e, file=sys.stderr)
    sys.exit(1)
"#,
        work = work_lit,
        body = body_indented
    )
}

fn print_diagnostics(diagnostics: &[Diagnostic]) -> bool {
    let mut had_errors = false;
    for d in diagnostics {
        if matches!(d.severity, pargen::DiagnosticSeverity::Error) {
            had_errors = true;
        }
        match &d.location {
            Some(loc) => eprintln!("{}: {}: {}", d.severity, loc, d.message),
            None => eprintln!("{}: {}", d.severity, d.message),
        }
        if let Some(note) = &d.note {
            eprintln!("  = note: {}", note);
        }
    }
    if had_errors {
        warn!("Grammar has errors; generation may fail");
    }
    had_errors
}

fn exit_code_for(had_errors: bool) -> ExitCode {
    if had_errors {
        ExitCode::from(1)
    } else {
        ExitCode::from(0)
    }
}
