use super::{outline, program};
use crate::redact::MASK;

fn shown(command: &str) -> String {
    outline(command)
        .unwrap_or_else(|| command.to_owned())
        .replace(MASK, "•")
}

#[test]
fn only_the_part_that_may_write_a_credential_file_is_shortened() {
    for (command, expected) in [
        ("echo demomarker > .env", "echo • > .env"),
        ("cat .env", "cat .env"),
        (
            "cd ~/shop && grep -n \"DB_HOST|DB\" .env | head -5",
            "cd ~/shop && grep -n \"DB_HOST|DB\" .env | head -5",
        ),
        (
            "cd ~/shop && echo demomarker | sudo tee -a .env; ls -l",
            "cd ~/shop && echo • | sudo tee -a .env; ls -l",
        ),
        (
            "printf '%s\\n' \"a; demomarker\" >> config/.env 2>&1",
            "printf • >> config/.env 2>&1",
        ),
        (
            "DB=demomarker ./setup --token=demomarker -pdemomarker ~/.ssh/id_rsa",
            "DB=• ./setup --token=• ~/.ssh/id_rsa",
        ),
        (
            "export DB=demomarker; git show HEAD:.env",
            "export DB=•; git show HEAD:.env",
        ),
        (
            "if test -f .env; then echo demomarker; fi",
            "if test -f .env; then echo •; fi",
        ),
        (
            "# it's a note\necho 'a; demomarker' > .env",
            "echo • > .env",
        ),
        ("cat .env \\\n  | grep DB", "cat .env \\\n  | grep DB"),
        ("{ echo demomarker; } > .env", "{ echo •; } > .env"),
        (
            "cat .env 2>/dev/null |\n  wc -l",
            "cat .env 2>/dev/null |\n  wc -l",
        ),
        ("sed -i '' 's/a/demomarker/' .env", "sed -i • .env"),
        ("node -e \"write('.env', 'demomarker')\"", "node -e • .env"),
    ] {
        assert_eq!(shown(command), expected, "{command}");
    }
}

#[test]
fn text_handed_to_a_command_is_always_hidden() {
    for (command, expected) in [
        (
            "cat > src/key.rs <<'EOF'\nlet file = \".env\"; demomarker\nEOF\ncargo test -p shop",
            "cat > src/key.rs <<'EOF'\n•\ncargo test -p shop",
        ),
        (
            "tee .env <<-EOF\nA; demomarker\n\tEOF\nls",
            "tee .env <<-EOF\n•\nls",
        ),
        (
            "cat > .env <<EOF\n  EOF\ndemomarker\nEOF\nls",
            "cat > .env <<EOF\n•\nls",
        ),
        (
            "tee .env <<-'EOF'\nA=1\nEOF\ncargo test && git status",
            "tee .env <<-EOF\n•\ncargo test && git status",
        ),
        ("cat > .env <<EOF\ndemomarker", "cat > .env <<EOF\n•"),
        ("cat <<< demomarker > .env", "cat <<< • > .env"),
        (
            "*** Begin Patch\n*** Update File: .env\n demomarker\n+a; demomarker",
            "• .env",
        ),
        ("echo 'demomarker > .env", "• .env"),
    ] {
        assert_eq!(shown(command), expected, "{command}");
    }
}

#[test]
fn a_command_inside_another_one_is_judged_too() {
    for command in [
        "cat $(echo demomarker > .env)",
        "cat \"$(echo demomarker > .env)\"",
        "cat `echo demomarker > .env`",
        "cat <(echo demomarker) .env",
        "find . -exec sh -c 'echo demomarker > .env' \\;",
        "git -c alias.x='!echo demomarker > .env' x",
        "grep -h demomarker notes &> .env",
        "echo $'it\\'s; demomarker' > .env",
        "make env DB=demomarker OUT=.env",
        "f=.env; make env DB=demomarker",
        "npm run set-env -- DB demomarker .env",
        "f=.env; npm run set-env -- DB demomarker $f",
        "git config --file .env db.pass demomarker",
        "source ./set.sh demomarker .env",
        "echo $(date) demomarker > .env",
        "echo <(date) demomarker > .env",
        "cp /dev/stdin .env <<< demomarker",
        "cp /dev/stdin .env 0<<< demomarker",
        "grep demomarker notes |\n tee .env",
        "echo a \\\n demomarker > .env",
        "(echo demomarker; date) > .env",
        "bash -c \"echo demomarker > .env\"",
        ">.env echo demomarker",
        "ls | xargs echo demomarker > .env",
        "x=.env; for v in demomarker; do echo $v > $x; done",
    ] {
        assert!(!shown(command).contains("demomarker"), "{}", shown(command));
    }
}

#[test]
fn reading_environment_variables_in_code_does_not_touch_a_file() {
    for command in [
        "rg process.env src",
        "node -e '({...process.env})'",
        "rg 'import.meta.env' src/app.ts",
    ] {
        assert_eq!(outline(command), None, "{command}");
    }
    for command in [
        "cat production.env",
        "cat config/process.env",
        "cat preprocess.env",
    ] {
        assert!(outline(command).is_some(), "{command}");
    }
}

#[test]
fn a_command_in_an_array_is_summarized_like_the_same_line_in_a_shell() {
    for (words, expected) in [
        (&["npm", "run", "lint"][..], "npm run lint"),
        (&["env", "node", "bin/check.js"], "env node bin/check.js"),
        (&["env", "KEY=demomarker", "node"], "env KEY=• node"),
        (&["notify", "it's demomarker; rm", "-v"], "notify • -v"),
        (&["make", "KEY=demomarker"], "make •"),
        (
            &["/opt/bin/x", "--token=demomarker"],
            "/opt/bin/x --token=•",
        ),
    ] {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        let shown = program(&words).unwrap_or_default().replace(MASK, "•");
        assert_eq!(shown, expected);
    }
}
