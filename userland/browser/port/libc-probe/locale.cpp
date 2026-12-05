// SpiderMonkey's diagnostics use C++ locales and streams even without JIT.
#include <locale>
#include <sstream>

namespace {
int initialized;
struct Startup {
    Startup() { initialized = 1; }
} startup;
}

extern "C" int probe_cpp_locale()
{
    const std::locale classic("C");
    std::ostringstream text;
    text.imbue(classic);
    text << 321 << ' ' << std::toupper('z', classic);
    return initialized && text.str() == "321 Z" && std::isspace('\t', classic);
}
