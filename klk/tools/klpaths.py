"""The checkout and the default compiler, shared by klk/tools' Python tools (SELF_HOSTING_PLAN
§81.7: one copy of `default_klc()`, not nine)."""
import os

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def default_klc():
    """The compiler by default: bootstrap/build.sh's build/klc (since h2 the only klc,
    SELF_HOSTING_PLAN §85)."""
    return os.path.join(REPO, 'build/klc')
