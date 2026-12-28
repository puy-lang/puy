program Main;

// A failed Exec is an exception like any other: this program goes on with its own directory,
// streams and signals. The interpreter that is not there fails last, after all else was set.
uses
  Puy.Process, System.IOUtils, System.SysUtils;

procedure Fails(const Command: TCommand);
begin
  var Before := GetCurrentDir;
  try
    Command.Exec;
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  if GetCurrentDir <> Before then
    WriteLn('the directory is ', GetCurrentDir);
end;

begin
  TFile.WriteAllText('broken', '#!/nowhere/sh'#10);
  TFile.WriteAllText('plain', '');
  TDirectory.CreateDirectory('sub');
  TCommand.Create('/bin/chmod').Args(['755', 'broken']).Output;
  Fails(TCommand.Create('puy-no-such-program').NewProcessGroup.NewProcessGroup(False));
  Fails(TCommand.Create('/nowhere/program'));
  Fails(TCommand.Create('./plain'));
  Fails(TCommand.Create('/bin/sh').Dir('nowhere'));
  Fails(TCommand.Create('/bin/sh').Dir('plain'));
  Fails(TCommand.Create('/bin/sh').Stdin(TStdio.FromFile('nowhere.txt')));
  Fails(TCommand.Create('/bin/sh').User('puy-no-such-user'));
  Fails(
    TCommand.Create('../broken').Dir('sub').Stdin(TStdio.Null)
      .Stdout(TStdio.FromFile('out.txt')).Stderr(TStdio.FromFile('err.txt'))
  );
  WriteLn(ErrOutput, 'the error stream');
  WriteLn('files: "', TFile.ReadAllText('out.txt'), TFile.ReadAllText('err.txt'), '"');
  var Line: string;
  ReadLn(Line);
  WriteLn('input: ', Line);
  // A write to a pipe that nobody reads is still an error and not the end
  var Child := TCommand.Create('/bin/sh').Args(['-c', 'exec <&-']).Stdin(TStdio.Pipe).Spawn;
  Child.Wait;
  try
    Child.Stdin.WriteBuffer(TEncoding.UTF8.GetBytes('x'), 1);
    WriteLn('written');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  TCommand.Create('/bin/echo').Arg('at last').Exec;
end.
