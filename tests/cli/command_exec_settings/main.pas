program Main;

// Exec keeps the process, and gives the program the settings of the command.
uses
  Puy.OS, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

// Runs the part Name of this program, which replaces itself.
procedure Show(const Name: string);
begin
  var Child := TCommand.CreateRole(Name, []).Env('KEPT', 'kept').Stdout(TStdio.Pipe).Spawn;
  var Output := Child.Communicate;
  WriteLn(Name, ' ', Output.Status.ToString, ': ',
    StringReplace(Trim(Output.StdoutText), '<pid>' + IntToStr(Child.Pid), 'same process', []));
end;

function Shell(const Script: string): TCommand;
begin
  Result := TCommand.Create('sh').Args(['-c', Script, 'name', 'a b', '']);
end;

begin
  var Role := TAppWorker.Role;
  if Role = 'process' then
    Shell('echo "<pid>$$"').Exec
  else if Role = 'arguments' then
    Shell('echo "$0,$1,$2,$#"').Exec
  else if Role = 'environment' then
    Shell('echo "$KEPT,$ADDED,$PUY_APP_ROLE"').Env('ADDED', 'added').Exec
  else if Role = 'cleared' then
    TCommand.Create('/bin/sh').Args(['-c', 'echo "$KEPT,$ADDED"']).EnvClear.Env('ADDED', 'added')
      .Exec
  else if Role = 'directory' then
    TCommand.Create('./script').Dir('sub').Exec
  else if Role = 'files' then
    Shell('cat; echo error >&2').Stdin(TStdio.FromFile('in.txt')).Stdout(TStdio.FromFile('out.txt'))
      .Stderr(TStdio.FromFile('out.txt', True)).Exec
  else if Role = 'null' then
    Shell('cat; echo lost >&2').Stdin(TStdio.Null).Stderr(TStdio.Null).Exec
  else if Role = 'signals' then
    Shell('kill -s PIPE $$; exit 3').Exec
  else if Role = 'self' then
    TCommand.CreateRole('again', ['x']).Exec
  else if Role = 'again' then
    WriteLn('again ', ParamStr(1))
  else
  begin
    TDirectory.CreateDirectory('sub');
    // Neither a binary nor with a line that says what runs it: the shell does
    TFile.WriteAllText('sub/script', 'echo "in ${PWD##*/}"'#10);
    TCommand.Create('/bin/chmod').Args(['755', 'sub/script']).Output;
    TFile.WriteAllText('in.txt', 'input'#10);
    for var Name in ['process', 'arguments', 'environment', 'cleared', 'directory', 'files', 'null',
        'signals', 'self'] do
      Show(Name);
    Write(TFile.ReadAllText('out.txt'));
  end;
end.
