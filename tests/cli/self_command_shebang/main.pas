program Main;

// The shebang form (`puy <options> main.pas`, no command) gives `run` first and the options after
// it in TRuntime.SelfCommand (docs/spec/stdlib/Puy.Runtime/README.md 7), and the child runs the
// same program with the same `--define`.

uses
  Puy.Process,
  Puy.Runtime,
  System.SysUtils;

begin
  if ParamStr(1) = 'child' then
  begin
    {$IFDEF EXTRA}
    WriteLn('child: EXTRA is defined');
    {$ENDIF}
    Exit;
  end;
  var C := TRuntime.SelfCommand;
  for var I := 1 to High(C) - 2 do
    Write(C[I], ' ');
  WriteLn(C[High(C) - 1] = ExpandFileName('main.pas'), ' ', C[High(C)]);
  Write(TCommand.CreateSelf.Arg('child').Output.StdoutText);
end.
