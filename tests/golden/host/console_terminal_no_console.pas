// puy-test: no-console
program ConsoleTerminalNoConsole;

// Without a `Console` (docs/spec/stdlib/Puy.Console/README.md 5, 6) nothing is a terminal, and
// the size and raw mode name what is missing. The exit code tells the two (nothing is written).

uses
  System.SysUtils, Puy.Console;

begin
  if TConsole.IsTerminal(TStandardStream.Output) then
    Halt(2);
  try
    WriteLn(TConsole.Size.Rows);
  except
    on E: ENotSupportedException do
      if E.Message <> 'not supported on this target: Console.Size' then
        raise;
  end;
  TConsole.WithRawMode(procedure begin end);
end.
