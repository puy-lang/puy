program Main;

// TRuntime.SelfCommand of `puy run` (docs/spec/stdlib/Puy.Runtime/README.md 7): puy, `run`, the
// options as written, the entry file made absolute and `--`. The child TCommand.CreateSelf
// starts runs the same program with the same `--define`, from another working directory, and
// gets every argument after `--` as its own (even `--` and `-e`).

uses
  Puy.OS,
  Puy.Process,
  Puy.Runtime,
  System.SysUtils;

begin
  if ParamStr(1) = 'child' then
  begin
    WriteLn('child: ', TRuntime.BuildInfo.ProgramName, ' ', ParamCount);
    for var I := 2 to ParamCount do
      WriteLn('  [', ParamStr(I), ']');
    {$IFDEF EXTRA}
    WriteLn('  EXTRA is defined');
    {$ENDIF}
    Exit;
  end;
  var C := TRuntime.SelfCommand;
  WriteLn('length = ', Length(C));
  WriteLn('executable = ', C[0] = GetExecutablePath);
  WriteLn('options = ', C[1], ' ', C[2], ' ', C[3]);
  WriteLn('entry = ', C[4] = ExpandFileName('main.pas'));
  WriteLn('last = ', C[5]);
  CreateDir('sub');
  SetCurrentDir('sub');
  Write(TCommand.CreateSelf.Args(['child', '--', '-e', 'a b']).Output.StdoutText);
end.
