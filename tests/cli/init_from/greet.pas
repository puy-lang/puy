#!/usr/bin/env puy
(*! puy
edition = "2027"

# Settings of the run
[runtime]
log-level = "info"
*)
program Greet;

// A script made into a package by `puy init --from`
procedure Greet(const Name: string);
begin
  WriteLn('Hello, ', Name, '!');
end;

begin
  Greet('world');
end.
