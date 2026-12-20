"""Lower a pinned subset of Polymer OOBE into no_std, typed screen bindings.

Inputs are vendored, never fetched at build time. Fail closed on changes to
the upstream event/step contracts. No arbitrary JS or markup is executed.
"""
from html.parser import HTMLParser
from pathlib import Path
import re
import sys

ROOT = Path("chromium")


class Dialogs(HTMLParser):
    """MultiStepMixin.refreshStepBindings, evaluated at build time."""
    def __init__(self):
        super().__init__()
        self.steps = {}
        self.handlers = set()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag in ("oobe-welcome-dialog", "oobe-adaptive-dialog", "oobe-loading-dialog"):
            for step in attrs["for-step"].split(","):
                self.steps[step.strip()] = tag
        for key, value in attrs.items():
            if key.startswith("on-"):
                self.handlers.add(value)


def variant(s):
    return "".join(word.capitalize() for word in s.split("-"))


# Only compile handlers for native capabilities. No Gaia, feedback, demo,
# enterprise enrollment, remote configuration or device requisition.
screens = {
    "oobe/welcome": ("WelcomeScreenState", ["onWelcomeNextButtonClicked",
        "onWelcomeSelectLanguageButtonClicked", "onWelcomeAccessibilityButtonClicked",
        "onWelcomeTimezoneButtonClicked", "onLanguageSelected", "onKeyboardSelected",
        "onTimezoneSelected", "closeLanguageSection", "closeAccessibilitySection",
        "closeTimezoneSection"]),
    "oobe/oobe_network": ("NetworkScreenStates", ["onContinue", "onBackClicked"]),
    "common/os_install": ("OsInstallScreenSteps", ["onBack", "onIntroNextButtonPressed",
        "onCloseConfirmDialogButtonPressed", "onConfirmNextButtonPressed",
        "onErrorShutdownButtonPressed", "onServiceLogsLinkClicked", "hideServiceLogsDialog"]),
    "osauth/local_password_setup": ("LocalPasswordSetupState", ["onBackClicked", "onSubmit"]),
    "common/theme_selection": ("ThemeSelectionStep", ["onNextClicked_", "onReturnClicked_"]),
}
steps, actions, translations, defaults = {}, {}, set(), {}
for name, (enum, handlers) in screens.items():
    path = ROOT / "screens" / name
    ts = path.with_suffix(".ts").read_text()
    html = path.with_suffix(".html").read_text()
    view = Dialogs()
    view.feed(html)
    translations.update(re.findall(r"i18nDynamic\(\s*locale,\s*'(\w+)'", html))
    translations.update(re.findall(r'title-key="(\w+)"', html))
    screen = re.search(r"initializeLoginScreen\('(\w+)'\)", ts)[1]
    enums = {key: dict(re.findall(r"(\w+)\s*=\s*'([^']+)'", body))
             for key, body in re.findall(r"enum (\w+) \{(.*?)\}", ts, re.S)}
    initial = re.search(r"defaultUIStep\(\)(?:: \w+)? \{\s*return (\w+)\.(\w+);", ts)
    if not initial or initial[1] != enum:
        raise ValueError(f"{screen}: unsupported defaultUIStep")
    defaults[screen.removesuffix("Screen")] = enums[enum][initial[2]]
    for step in enums[enum].values():
        if step in ("advanced-options", "quick-start-connecting"):
            continue
        loading = view.steps[step] == "oobe-loading-dialog"
        assert step not in steps
        steps[step] = (screen, loading)
    for handler in handlers:
        assert handler in view.handlers, (name, handler)
        def method(method_name):
            return re.search(r"\n  (?:private |async )*" + method_name + r"\([^)]*\)[^{]*\{(.*?)\n  \}", ts, re.S)[1]
        body = method(handler)
        for delegate in re.findall(r"this\.(applySelected\w+)\(", body):
            body += method(delegate)
        signals = []
        # Modal effects precede userActed in OsInstall. Resolve only literal
        # template IDs. focusLogsLink has two anchors, one per failure state;
        # both map to the native log action on return.
        selectors = dict(re.findall(
            r"const (\w+)\s*=\s*this\.shadowRoot\?\.querySelector<\w+>\(\s*'#(\w+)'", body))
        for element, effect in re.findall(r"(\w+)\.(showDialog|hideDialog|focus)\(\)", body):
            target = selectors[element]
            assert f'id="{target}"' in html
            op = {"showDialog": "Open", "hideDialog": "Close", "focus": "Focus"}[effect]
            signals.append(f'Signal::{op}("{target}")')
        if "this.focusLogsLink();" in body:
            assert "'#serviceLogsLink'" in method("focusLogsLink")
            signals.append('Signal::Focus("serviceLogsLink")')
        for call, literal, kind, key in re.findall(
                r"this\.(userActed|setUIStep)\(\[?\s*(?:'([^']+)'|(\w+)\.(\w+))", body):
            value = literal or enums[kind][key]
            if call == "setUIStep":
                assert value in view.steps
                signals.append(f"Signal::Show(Step::{variant(value)})")
            else:
                signals.append(f'Signal::Act("{value}")')
        assert signals, (screen, handler)
        actions[screen, handler] = ", ".join(signals)

with Path(sys.argv[1]).open("w") as out:
    print("#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Step {", file=out)
    for step in steps:
        print(variant(step) + ",", file=out)
    print("}\npub enum Screen {", ", ".join(defaults), "}", file=out)
    print("impl Screen { pub const fn initial(self) -> Step { match self {", file=out)
    for screen, step in defaults.items():
        print(f"Self::{screen} => Step::{variant(step)},", file=out)
    print("}}}\nimpl Step { pub fn binding(self) -> (&'static str, &'static str, bool) { match self {", file=out)
    for step, (screen, loading) in steps.items():
        print(f'Self::{variant(step)} => ("{screen}", "{step}", {str(loading).lower()}),', file=out)
    print("}} pub fn dispatch(self, event: &str) -> &'static [Signal] { match (self.binding().0,event) {", file=out)
    for (screen, handler), signals in actions.items():
        print(f'("{screen}", "{handler}") => &[{signals}],', file=out)
    print("_ => &[], }}}", file=out)
    print("#[derive(Clone, Copy)] pub enum Message {", file=out)
    for key in sorted(translations):
        print(f"    {key[0].upper() + key[1:]},", file=out)
    print("}", file=out)

# Translate the adaptive dialog header clamps and boot transition tokens.
adaptive = (ROOT / "components/dialogs/oobe_adaptive_dialog.html").read_text()
css = (ROOT / "oobe.css").read_text()
sizes = re.findall(r"header-width: clamp\((\d+)px,\s*calc\(([\d.]+).*?, (\d+)px\)", adaptive, re.S)
assert len(sizes) == 2, sizes
duration = re.search(r"transition: transform (\d+ms) ease-in-out", css)[1]
with Path(sys.argv[2]).open("w") as out:
    print("export global Adaptive {", file=out)
    for (low, fraction, high), axis in zip(sizes, ("landscape", "portrait")):
        print(f"public pure function {axis}(w: length) -> length {{ return clamp(w * {fraction}, {low}px, {high}px); }}", file=out)
    print(f"out property <duration> transition: {duration}; }}", file=out)
