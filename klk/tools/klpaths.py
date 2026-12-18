"""The checkout and the default compiler, shared by klk/tools' Python tools (SELF_HOSTING_PLAN
§81.7: one copy of `default_klc()`, not nine)."""
import os

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def default_klc():
    """The compiler by default: the Rust klc while there is one, else bootstrap/build.sh's
    build/klc (after h2, SELF_HOSTING_PLAN §81)."""
    k = os.path.join(REPO, 'target/release/klc')
    return k if os.path.exists(k) else os.path.join(REPO, 'build/klc')
