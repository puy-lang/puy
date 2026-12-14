program RuntimeWarningsInvalid;

// A name that is not that of a runtime warning in PUY_RUNTIME_WARNINGS stops the program before it
// runs (F0006; docs/spec/tasks.md 10.0).
begin
  WriteLn('This program should not run');
end.
