#include <stdexcept>

// Audit.
static void todo_helper(int value) {
    int limit = 0 /* hole limit: the largest value allowed */;
    throw std::logic_error("hole body: what the helper does with value under limit");
}
