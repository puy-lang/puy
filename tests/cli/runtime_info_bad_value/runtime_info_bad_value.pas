program RuntimeInfoBadValue;

// A value of --runtime-info other than startup, exit or both is a usage error.
begin
  WriteLn('This program should not run');
end.
