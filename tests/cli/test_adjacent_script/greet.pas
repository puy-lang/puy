#!/usr/bin/env puy
// A script without a package: `puy test greet.pas` runs `greet_test.pas`

type
  TGreeting = (Hello, Bye);

function Greet(G: TGreeting; const Name: string): string;
begin
  if G = TGreeting.Hello then
    Result := 'hello, ' + Name
  else
    Result := 'bye, ' + Name;
end;

WriteLn(Greet(Hello, 'world'));
