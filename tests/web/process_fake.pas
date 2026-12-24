program ProcessFake;

// What `process.spawn` may give, and how it may fail (docs/spec/web.md 4.12): the least a child
// has, ends that are not known, streams left open by a child that was cut off.

uses
  Puy.IO,
  Puy.Process,
  Puy.Signals,
  System.SysUtils;

procedure Fails(const What: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(What, ': nothing');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind = TIOErrorKind.ekNotFound, ': ', E.Message);
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Bare := TCommand.Create('bare').Input('dropped').Output(False);
  WriteLn('bare: ', Bare.Status.ToString, ', ', Length(Bare.Stdout), ' and ', Length(Bare.Stderr), ' bytes');
  WriteLn('number: ', TCommand.Create('number').Status.ToString);
  WriteLn('name: ', TCommand.Create('name').Status.ToString);
  WriteLn('crashed: ', TCommand.Create('crashed').Status.ToString);
  Write(
    TCommand.Create('request').Args(['a', '']).Env('HELLO', 'w').Dir('/tmp').NewProcessGroup.KillOnParentExit
      .Output.StdoutText
  );
  var Unknown: TArray<string> := ['lost', 'unknown'];
  for var Name in Unknown do
    Fails(
      Name,
      procedure
      begin
        TCommand.Create(Name).Status;
      end
    );
  var Failing: TArray<string> := ['refused', 'unsupported', 'missing', 'broken', 'nothing', 'streamless', 'rejected'];
  for var Name in Failing do
    Fails(
      Name,
      procedure
      begin
        TCommand.Create(Name).Spawn;
      end
    );
  // Its streams end with it
  var Open := TCommand.Create('open').Stdin(TStdio.Pipe).Stdout(TStdio.Pipe).Spawn;
  Open.Kill;
  WriteLn('open: ', Open.Wait.ToString);
  Fails(
    'write',
    procedure
    begin
      Open.Stdin.WriteText('late');
    end
  );
  WriteLn('open said: ', Open.Communicate.StdoutText.Trim);
end.
