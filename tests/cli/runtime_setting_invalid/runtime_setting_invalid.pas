program RuntimeSettingInvalid;

// An invalid runtime setting stops the program before it writes to stdout (F0006).
begin
  WriteLn('This program should not run');
end.
