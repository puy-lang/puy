program TlsTrustExcludeInvalid;

// A trust exclusion that is not a SHA-256 prevents the runtime from starting.
begin
  WriteLn('This program should not run');
end.
