//! Given some Python code, which dead code does condor report?

use std::path::Path;
use std::sync::Arc;

use condor_core::{Analysis, ScanOptions};

/// Scan `files` (name, source) together; return `(kind, name, line, confidence)`
/// for each reported item, in report order.
fn findings(files: &[(&str, &str)]) -> Vec<(String, String, u32, u8)> {
    let python = condor_python::Python::bundled();
    let opts = ScanOptions {
        cwd: "/project".into(),
        call_hints: condor_python::plugins::call_hints(&python.plugins),
        ..ScanOptions::default()
    };
    let mut analysis = Analysis::default();
    for (name, source) in files {
        let path: Arc<Path> = Arc::from(Path::new("/project").join(name).as_path());
        analysis.push(condor_python::scanner::scan(source, path, &opts));
    }
    condor_python::plugins::apply(&mut analysis, &python.plugins);
    analysis.check_whitelist_entries(Path::new("/project"));
    analysis
        .unused_code(0, false)
        .into_iter()
        .map(|i| {
            (
                i.kind.as_str().to_string(),
                i.name.clone(),
                i.first_line,
                i.confidence,
            )
        })
        .collect()
}

fn names(files: &[(&str, &str)]) -> Vec<String> {
    findings(files)
        .into_iter()
        .map(|(_, name, _, _)| name)
        .collect()
}

#[test]
fn unused_helper_is_reported() {
    let code = "def useful_load():\n    return 1\n\ndef main():\n    return 2\n\nmain()\n";
    assert_eq!(
        findings(&[("app.py", code)]),
        vec![("function".into(), "useful_load".into(), 1, 60)]
    );
}

#[test]
fn use_in_another_file_counts() {
    let files = [
        ("a.py", "def helper():\n    pass\n"),
        ("b.py", "from a import helper\nhelper()\n"),
    ];
    assert_eq!(names(&files), Vec::<String>::new());
}

#[test]
fn confidences() {
    let code = "import os\n\ndef f(arg):\n    return 1\n    print('dead')\n\nf(1)\n";
    assert_eq!(
        findings(&[("m.py", code)]),
        vec![
            ("import".into(), "os".into(), 1, 90),
            ("variable".into(), "arg".into(), 3, 100),
            ("unreachable_code".into(), "return".into(), 5, 100),
        ]
    );
}

#[test]
fn names_in_type_comments_are_used() {
    let code = "from typing import Dict, List\nx = {}  # type: Dict[str, int]\nprint(x)\n";
    assert_eq!(names(&[("m.py", code)]), vec!["List".to_string()]);
}

#[test]
fn format_strings_with_locals_use_names() {
    let code = "def f():\n    a = 1\n    b = 2\n    return '{a}'.format(**locals()) + '%(b)s' % locals()\nf()\n";
    assert_eq!(names(&[("m.py", code)]), Vec::<String>::new());
}

#[test]
fn all_getattr_and_hasattr_use_names() {
    let code = "__all__ = ['exported']\ndef exported(): pass\ndef by_getattr(): pass\ndef by_hasattr(): pass\n\
                getattr(x, 'by_getattr')\nhasattr(x, 'by_hasattr')\n";
    assert_eq!(names(&[("m.py", code)]), Vec::<String>::new());
}

#[test]
fn noqa_suppresses_findings() {
    let code = "import os  # noqa: F401\ndef f():  # noqa: V103\n    pass\ndef g():  # noqa\n    pass\ndef h():  # noqa: V101\n    pass\n";
    assert_eq!(names(&[("m.py", code)]), vec!["h".to_string()]);
}

#[test]
fn constant_conditions() {
    let code = "def f(x):\n    if False:\n        x()\n    while 0:\n        x()\n    return 1 if True else 2\nf(1)\n";
    let messages: Vec<String> = findings(&[("m.py", code)])
        .into_iter()
        .map(|(_, n, l, _)| format!("{n}:{l}"))
        .collect();
    assert_eq!(messages, vec!["if:2", "while:4", "ternary:6"]);
}

#[test]
fn ignored_names() {
    let code = "_private = 1\n__dunder__ = 2\nclass C:\n    def __init__(self):\n        pass\n";
    assert_eq!(names(&[("m.py", code)]), vec!["C".to_string()]);
}

#[test]
fn syntax_error_is_invalid_input() {
    let opts = ScanOptions::default();
    let scan = condor_python::scanner::scan("def f(:\n", Arc::from(Path::new("bad.py")), &opts);
    assert!(scan.invalid_input);
    assert!(scan.items.is_empty());
}

// ----- condor's rules beyond vulture (spec/improvements.md) -----------------

#[test]
fn i1_interface_parameters_are_not_reported() {
    let code = "\
from typing import Protocol, overload, override
from abc import abstractmethod

class Logger(Protocol):
    def log(self, level, msg): ...

class Base:
    @abstractmethod
    def run(self, job): pass

    def hook(self, event):
        raise NotImplementedError

    @overload
    def get(self, key: int) -> int: ...

class Child(Base):
    @override
    def run(self, job):
        return 1

def placeholder(arg):
    pass

for o in (Logger, Child): o.log, o.run, o.hook, o.get
";
    assert_eq!(
        names(&[("m.py", code)]),
        vec!["placeholder".to_string(), "arg".to_string()]
    );
}

#[test]
fn i2_declarative_class_fields_are_used() {
    let code = "\
from dataclasses import dataclass
from enum import Enum
from typing import TypedDict

@dataclass
class User:
    name: str
    CONSTANT = 1

class Admin(User):
    level: int

class Movie(TypedDict):
    title: str

class Color(Enum):
    RED = 1

class Plain:
    field: int

print(User, Admin, Movie, Color, Plain)
";
    assert_eq!(
        names(&[("m.py", code)]),
        vec!["CONSTANT".to_string(), "field".to_string()]
    );
}

#[test]
fn i2_subclasses_across_files() {
    let files = [
        (
            "models.py",
            "from pydantic import BaseModel\nclass Base(BaseModel):\n    id: int\n",
        ),
        (
            "user.py",
            "from models import Base\nclass User(Base):\n    email: str\nprint(User)\n",
        ),
    ];
    assert_eq!(names(&files), Vec::<String>::new());
}

#[test]
fn i3_pytest_fixtures() {
    let files = [
        (
            "tests/conftest.py",
            "import pytest\n\n@pytest.fixture\ndef db():\n    return 1\n\n@pytest.fixture(name='client')\ndef make_client(db):\n    return db\n\n\
             @pytest.fixture(autouse=True)\ndef reset():\n    pass\n\n@pytest.fixture\ndef unused_fixture():\n    pass\n",
        ),
        (
            "tests/test_app.py",
            "def test_x(client, tmp_path):\n    pass\n",
        ),
    ];
    assert_eq!(names(&files), vec!["unused_fixture".to_string()]);
}

#[test]
fn i5_generator_stub_is_not_unreachable() {
    let code = "class A:\n    def items(self):\n        raise NotImplementedError\n        yield\nA().items\n";
    assert_eq!(names(&[("m.py", code)]), Vec::<String>::new());
}

#[test]
fn i6_self_references_do_not_count() {
    let code = "\
def walk(node):
    return [walk(c) for c in node]

class Tree:
    def visit(self):
        self.visit()
    @classmethod
    def build(cls):
        return Tree()
    def save(self):
        super().save()
    def close(self):
        self._f.close()

def data():
    data = 1
    return data

def resolve_user(info):
    return info

class Query:
    def resolve_user(self, info):
        return resolve_user(info)

Query().resolve_user
";
    // `save` calls the base class and `close` delegates, so both count as
    // used; `data` binds its own name, so its reference is to the variable;
    // inside method `resolve_user`, the bare name is the module function.
    assert_eq!(
        names(&[("m.py", code)]),
        vec![
            "walk".to_string(),
            "Tree".to_string(),
            "visit".to_string(),
            "build".to_string(),
            "cls".to_string()
        ]
    );
}

#[test]
fn i7_stale_whitelist_entries() {
    let files = [
        ("pkg/a.py", "def renamed():\n    pass\nrenamed()\n"),
        ("pkg/b.py", "def zeta():\n    pass\n"),
        (
            "whitelist.py",
            "zeta  # unused function (pkg/a.py:1)\nrenamed  # unused function (pkg/a.py:1)\n",
        ),
    ];
    let found = findings(&files);
    assert!(
        found.contains(&("function".into(), "zeta".into(), 1, 60)),
        "{found:?}"
    );
    assert!(
        found.contains(&("whitelist_entry".into(), "zeta".into(), 1, 100)),
        "{found:?}"
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn bundled_plugins_are_valid() {
    let names: Vec<String> = condor_python::Python::bundled()
        .plugins
        .into_iter()
        .map(|p| p.plugin.name)
        .collect();
    for expected in [
        "abc",
        "dataclasses",
        "enum",
        "typing",
        "pytest",
        "pydantic",
        "attrs",
        "django",
        "celery",
        "flask",
        "fastapi",
        "click",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} missing from {names:?}"
        );
    }
}

#[test]
fn plugins_resolve_imports() {
    // `pd.BaseModel` resolves to `pydantic.BaseModel`; a local `BaseModel`
    // in a project that does not import pydantic is not a model.
    let files = [
        (
            "a.py",
            "import pydantic as pd\nclass A(pd.BaseModel):\n    x: int\nprint(A)\n",
        ),
        (
            "b.py",
            "class BaseModel:\n    pass\nclass B(BaseModel):\n    y: int\nprint(B)\n",
        ),
    ];
    assert_eq!(names(&files), vec!["y".to_string()]);
}

#[test]
fn framework_entry_points() {
    let files = [
        (
            "api.py",
            "from fastapi import FastAPI\napp = FastAPI()\n\n@app.get('/')\ndef index():\n    pass\n\ndef helper():\n    pass\n",
        ),
        (
            "cli.py",
            "import click\n\n@click.group()\ndef cli():\n    pass\n\n@cli.command()\ndef run():\n    pass\n",
        ),
    ];
    assert_eq!(names(&files), vec!["helper".to_string()]);
}

// ----- regressions found by the 0.2.0 audit --------------------------------

#[test]
fn whitelist_entries_for_names_still_defined_are_not_stale() {
    let app = "from enum import Enum\nclass Color(Enum):\n    RED = 1\ndef handler(event):\n    \"\"\"cb\"\"\"\nimport os  # noqa\nprint(Color, handler)\n";
    let whitelist = "RED  # unused variable (app.py:3)\nevent  # unused variable (app.py:4)\nos  # unused import (app.py:6)\ngone  # unused function (app.py:7)\n";
    assert_eq!(
        names(&[("app.py", app), ("whitelist.py", whitelist)]),
        ["gone"]
    );
}

#[test]
fn plugins_tell_same_named_classes_apart() {
    let model = "from enum import Enum\nclass Status(Enum):\n    OK = 1\n";
    let other = "class Status:\n    DEAD_CONSTANT = 5\n    def __init__(self): pass\nStatus()\n";
    assert_eq!(
        names(&[("a.py", model), ("b.py", other)]),
        ["DEAD_CONSTANT"]
    );
    // A base imported from a project module resolves to that module's class.
    let models = "import pydantic as pd\nclass Base(pd.BaseModel):\n    x: int\n";
    let user = "from pkg.models import Base\nclass User(Base):\n    name: int\n";
    let unrelated =
        "class Base:\n    pass\nclass NotModel(Base):\n    should_report: int\nNotModel()\n";
    let found = names(&[
        ("pkg/models.py", models),
        ("pkg/user.py", user),
        ("other/collide.py", unrelated),
    ]);
    assert_eq!(found, ["should_report", "User"]);
}

#[test]
fn relative_bases_resolve() {
    let base = "from pydantic import BaseModel\nclass Base(BaseModel):\n    pass\n";
    let model = "from .base import Base\nclass Item(Base):\n    price: int\nItem()\n";
    assert_eq!(
        names(&[("pkg/base.py", base), ("pkg/item.py", model)]),
        Vec::<String>::new()
    );
}

#[test]
fn decorator_patterns_apply_where_the_framework_is_used() {
    let web = "import flask\napp = flask.Flask(__name__)\n@app.route('/')\ndef index(): pass\n";
    let util = "class R:\n    def delete(self, f): return f\nregistry = R()\n@registry.delete\ndef dead_handler(): pass\n";
    let views = "from web import app\n@app.get('/x')\ndef imported_app_view(): pass\n";
    assert_eq!(
        names(&[("web.py", web), ("util.py", util), ("views.py", views)]),
        ["dead_handler"]
    );
}

#[test]
fn only_not_implemented_makes_a_generator_stub() {
    let code = "def empty():\n    return\n    yield\n\ndef stub():\n    raise NotImplementedError\n    yield\nprint(empty, stub)\n";
    assert_eq!(
        findings(&[("g.py", code)]),
        vec![("unreachable_code".into(), "return".into(), 3, 100)]
    );
}

#[test]
fn protocol_implementations_are_not_protocols() {
    let code = "from typing import Protocol\nclass Reader(Protocol):\n    def read(self, n): ...\nclass FileReader(Reader):\n    def seek(self, offset):\n        return 0\nFileReader().seek(1)\nprint(Reader.read)\n";
    assert_eq!(names(&[("a.py", code)]), ["offset"]);
}

#[test]
fn framework_variables_and_validator_parameters() {
    let test = "import pytest\npytestmark = pytest.mark.usefixtures('db')\nunused = 1\ndef test_a():\n    pass\n";
    let model = "from pydantic import BaseModel, field_validator\nclass M(BaseModel):\n    x: int\n    @field_validator('x')\n    @classmethod\n    def check(cls, value):\n        return value\nprint(M)\n";
    assert_eq!(names(&[("test_a.py", test), ("m.py", model)]), ["unused"]);
}

#[test]
fn django_settings_are_used() {
    let models = "from django.db import models\nclass Order(models.Model):\n    total = models.IntegerField()\nprint(Order)\n";
    let settings = "import os\nTIMEOUT = 30\nDEBUG: bool = False\nhelper = 1\nNAMES = [1 for N in os.environ]\n\
                    def f():\n    LOCAL = 1\nclass C:\n    OPTION = 1\nprint(f, C)\n";
    let base = "SECRET_KEY = 'x'\n";
    let other = "MAX_ITEMS = 10\n";
    let files = [
        ("app/models.py", models),
        ("app/settings.py", settings),
        ("config/settings/base.py", base),
        ("app/constants.py", other),
        ("app/mysettings.py", other),
    ];
    // Settings are the upper-case module-level names of `settings` modules;
    // locals, class attributes and comprehension variables there are not.
    let mut found = names(&files);
    found.sort();
    assert_eq!(
        found,
        ["LOCAL", "MAX_ITEMS", "MAX_ITEMS", "N", "OPTION", "helper"]
    );
}

#[test]
fn settings_modules_need_the_project_to_use_django() {
    let settings = "TIMEOUT = 30\n";
    assert_eq!(
        names(&[
            ("app/settings.py", settings),
            ("app/main.py", "import os\nprint(os)\n")
        ]),
        ["TIMEOUT"]
    );
}

#[test]
fn settings_modules_are_named_within_the_project() {
    // The project lives in a directory named `settings`: its modules are not
    // `settings.*`.
    let models =
        "from django.db import models\nclass Order(models.Model):\n    pass\nprint(Order)\n";
    let files = [
        ("settings/app/models.py", models),
        ("settings/app/constants.py", "MAX_ITEMS = 10\n"),
    ];
    assert_eq!(names(&files), ["MAX_ITEMS"]);
}

#[test]
fn django_models_are_used_without_references() {
    // Django reaches models through its app registry, so no code needs to
    // name them; a class on a same-named base from elsewhere is not a model.
    let models = "from django.db import models\nclass Line(models.Model):\n    label = models.CharField(max_length=10)\n\
                  class Invoice(Line):\n    pass\nclass Totals:\n    pass\n";
    let other = "from orm import Model\nclass Record(Model):\n    pass\n";
    let mut found = names(&[("app/models.py", models), ("shop/records.py", other)]);
    found.sort();
    assert_eq!(found, ["Record", "Totals"]);
}

#[test]
fn django_urlconf_names_are_used() {
    let urls = "from django.urls import path\napp_name = 'app'\nurlpatterns = [path('', print)]\n\
                handler404 = 'app.views.not_found'\nprefix = 'app/'\n";
    let api = "urlpatterns = []\n";
    let other = "from django.conf import settings\nurlpatterns = []\nprint(settings)\n";
    let files = [
        ("app/urls.py", urls),
        ("config/urls/api.py", api),
        ("app/views.py", other),
    ];
    let mut found = names(&files);
    found.sort();
    assert_eq!(found, ["prefix", "urlpatterns"]);
}

#[test]
fn plugin_validation() {
    use condor_python::plugins::parse;
    let ok = |p: &str, s: &str| parse(p, s).map(|_| ()).map_err(|e| e.to_string());
    assert!(
        ok(
            "p.json",
            r#"{"$schema": "x", "plugin": {"name": "p"}, "used": [{"names": ["f"]}]}"#
        )
        .is_ok()
    );
    assert!(
        ok("p.toml", "[plugin]\nname = \"p\"\n[[used]]\nnames = []\n")
            .unwrap_err()
            .contains("empty list")
    );
    assert!(
        ok(
            "p.toml",
            "[plugin]\nname = \"p\"\nwhen_imported = [\"a.b\"]\n"
        )
        .unwrap_err()
        .contains("top-level")
    );
    assert!(
        ok("p.toml", "[plugin]\nname = \"\"\n")
            .unwrap_err()
            .contains("name")
    );
    assert!(
        ok(
            "p.toml",
            "[plugin]\nname = \"p\"\n[[used]]\nnames = [\"[f\"]\n"
        )
        .unwrap_err()
        .contains("unclosed")
    );
    assert!(ok("p.toml", "[plugin]\nname = \"p\"\n[[variables_used]]\nnames = [\"[A-Z]*\"]\nmodules = [\"conf.*\"]\n").is_ok());
    assert!(
        ok(
            "p.toml",
            "[plugin]\nname = \"p\"\n[[variables_used]]\nnames = [\"X\"]\nmodules = []\n"
        )
        .unwrap_err()
        .contains("empty list")
    );
    assert!(
        ok(
            "p.toml",
            "[plugin]\nname = \"p\"\n[[variables_used]]\nmodules = [\"conf\"]\n"
        )
        .unwrap_err()
        .contains("names")
    );
    assert!(ok("p.json", "[]").unwrap_err().contains("JSON object"));
    assert!(ok("p.yaml", "").unwrap_err().contains(".toml or .json"));
    let null = r#"{"plugin": {"name": "p"}, "injected_by_name": [{"providers": {"names": ["f"]}, "name_keyword": null}]}"#;
    assert!(ok("p.json", null).is_err());
}

#[test]
fn deep_class_hierarchies() {
    // Defined child first, so following bases goes deep.
    let mut code = String::new();
    for i in (1..20_000).rev() {
        code.push_str(&format!("class C{i}(C{}):\n    f{i}: int\n", i - 1));
    }
    code.push_str("import pydantic\nclass C0(pydantic.BaseModel):\n    pass\n");
    let found = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || names(&[("m.py", &code)]))
        .unwrap()
        .join()
        .unwrap();
    assert!(found.iter().all(|n| n.starts_with('C')), "fields are used");
}

#[test]
fn module_getattr_is_used() {
    let code = "def __getattr__(name):\n    return name\n\ndef __dir__():\n    return []\n\nclass A:\n    def helper(self):\n        pass\n\ndef unused():\n    pass\nA()\n";
    assert_eq!(names(&[("m.py", code)]), ["helper", "unused"]);
}
