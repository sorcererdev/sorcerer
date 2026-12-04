//! Audit.

pub fn todo_helper(value: void) void {
    const limit = @compileError("hole limit: the largest value allowed");
    @panic("hole body: what the helper does with value under limit");
}
