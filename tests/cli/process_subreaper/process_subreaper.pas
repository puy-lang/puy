program ProcessSubreaper;

// A subreaper adopts an orphaned grandchild. Without reaping it stays a zombie; turning the
// reaping on collects that zombie at once and later orphans as they end, while a child started
// with TCommand keeps its own exit status.
uses
  System.SysUtils, Puy.Process;

// The state letter of a process in /proc (R, S, Z, ...), or 'gone' once it was reaped.
function State(const Pid: string): string;
begin
  var Stat := TCommand.Create('/bin/cat').Arg('/proc/' + Pid + '/stat')
    .Stderr(TStdio.Null).Output(False).StdoutText;
  if Stat = '' then
    Exit('gone');
  Result := Copy(Stat, Pos(') ', Stat) + 2, 1);
end;

function WaitFor(const Pid, Expected: string): string;
begin
  Result := '';
  for var I := 1 to 200 do
  begin
    Result := State(Pid);
    if Result = Expected then
      Exit;
    Sleep(50);
  end;
end;

// Starts a shell that leaves a sleeping grandchild and exits; returns the grandchild's PID.
function Orphan: string;
begin
  var Output := TCommand.Create('/bin/sh')
    .Args(['-c', 'sleep 0.5 >/dev/null 2>&1 & echo $!']).Output;
  WriteLn('shell: ', Output.Status.ToString);
  Result := Trim(Output.StdoutText);
end;

begin
  TProcesses.BecomeSubreaper;
  WriteLn(TProcesses.ReapOrphans);
  TProcesses.BecomeSubreaper;

  TProcesses.ReapOrphans := False;
  var Pid := Orphan;
  WriteLn('without reaping: ', WaitFor(Pid, 'Z'));
  TProcesses.ReapOrphans := True;
  WriteLn('turned on: ', WaitFor(Pid, 'gone'));

  Pid := Orphan;
  WriteLn('child: ', TCommand.Create('/bin/sh').Args(['-c', 'exit 7']).Status.ToString);
  WriteLn('with reaping: ', WaitFor(Pid, 'gone'));
end.
