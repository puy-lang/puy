program TlsBlocklistInvalid;

// A blocklist file that cannot be parsed prevents the runtime from starting.
begin
  WriteLn('This program should not run');
end.
