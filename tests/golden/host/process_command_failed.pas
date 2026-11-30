// puy-test: native-only, test-child
program ProcessCommandFailed;

// Output raises ECommandFailed with the command, the status and the end of the standard error.
uses
  System.SysUtils, Puy.Process;

procedure Run(const Command: TCommand);
begin
  try
    Command.Output;
    WriteLn('no exception');
  except
    on E: ECommandFailed do
    begin
      WriteLn(E.Message.Replace(GetEnvironmentVariable('PUY_TEST_CHILD'), '<child>'));
      WriteLn(E.Status.Kind, ' ', E.Status.Code, ' [', E.Stderr.Trim, ']');
    end;
  end;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  Run(TCommand.Create(ProgramName).Args(['err=went wrong', 'exit=3']));
  // The empty argument is an unknown step of the child, which exits with 101.
  Run(TCommand.Create(ProgramName).Args(['out=it''s', '', 'a b', 'say "hi"']));
  Run(TCommand.Create(ProgramName).Arg('exit=0'));

  // Only the last 4 KiB of the standard error are kept.
  try
    TCommand.Create(ProgramName).Args(['spew=10000', 'err=end', 'exit=2']).Output;
  except
    on E: ECommandFailed do
      WriteLn(Length(E.Stderr), ' ', E.Stderr.EndsWith('end'#10), ' ', E.Stderr[1]);
  end;
  // A character cut by the limit is dropped rather than shown as U+FFFD.
  var Tail := StringOfChar('x', 4094);
  try
    TCommand.Create(ProgramName).Args(['err=é' + Tail, 'exit=2']).Output;
  except
    on E: ECommandFailed do
      WriteLn(Length(E.Stderr), ' ', E.Stderr.StartsWith('x'));
  end;

  // The standard error is empty when it is not captured.
  try
    TCommand.Create(ProgramName).Args(['err=hidden', 'exit=5']).Stderr(TStdio.Null).Output;
  except
    on E: ECommandFailed do WriteLn(E.Message.Contains('exit code 5'), ' [', E.Stderr, ']');
  end;

  var E := ECommandFailed.Create('tool --flag', Default(TExitStatus), 'detail');
  WriteLn(E.Message, ' ', E.Stderr);
end.
