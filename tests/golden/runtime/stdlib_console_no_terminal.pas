program StdlibConsoleNoTerminal;

// Where the standard streams are not a terminal (docs/spec/stdlib/Puy.Console/README.md 5, 6):
// `IsTerminal` is `False`, the size and raw mode raise `ENotSupportedException`, and the
// procedure is not called. At a terminal, see `crates/puy-cli/tests/console.rs`.

uses
  System.SysUtils, Puy.Console;

begin
  for var S in [TStandardStream.Input, TStandardStream.Output, TStandardStream.Error] do
    WriteLn(TConsole.IsTerminal(S));
  try
    WriteLn(TConsole.Size.Columns);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
  try
    TConsole.WithRawMode(
      procedure
      begin
        WriteLn('called');
      end
    );
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
  WriteLn('[', TConsole.ReadLine, ']');
end.
