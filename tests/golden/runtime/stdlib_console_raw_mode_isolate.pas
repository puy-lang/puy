program StdlibConsoleRawModeIsolate;

// Raw mode is for the main isolate, as reading standard input is
// (docs/spec/stdlib/Puy.Console/README.md 5; docs/spec/isolates.md 15.1). `IsTerminal` and `Size`
// (6) answer in the others too.

uses
  System.SysUtils, Puy.Console, Puy.Isolates;

begin
  WriteLn(
    TIsolate.Run<string>(
      function: string
      begin
        Result := 'called';
        try
          TConsole.WithRawMode(procedure begin end);
        except
          on E: EInvalidOperation do
            Result := E.Message;
        end;
        WriteLn(TConsole.IsTerminal(TStandardStream.Output));
        try
          WriteLn(TConsole.Size.Rows);
        except
          on E: ENotSupportedException do
            WriteLn(E.Message);
        end;
      end
    ).Value
  );
end.
