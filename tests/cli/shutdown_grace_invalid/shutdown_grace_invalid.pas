program ShutdownGraceInvalid;

// A grace period that is not milliseconds from 0 prevents the runtime from starting.
begin
  WriteLn('This program should not run');
end.
