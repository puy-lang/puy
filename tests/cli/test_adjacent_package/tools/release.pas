#!/usr/bin/env puy
// A script read as a unit by its test: its statements do not run, its variables are not seen

function Tag(const Version: string): string;
begin
  Result := 'v' + Version;
end;

var Last := Tag('1.0');
WriteLn('releasing ', Last);
