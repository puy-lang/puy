// puy-test: native-only, test-child
program ProcessOutput;

// Output captures standard output and error, writes Input, and honours explicit streams.
uses
  System.SysUtils, Puy.Process;

function Bytes(const Values: array of Byte): TBytes;
begin
  SetLength(Result, Length(Values));
  for var I := 0 to High(Values) do
    Result[I] := Values[I];
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Output := TCommand.Create(ProgramName).Args(['out=hello', 'err=oops', 'out=été']).Output;
  WriteLn(Output.Status.ToString, ' ', Length(Output.Stdout), ' ', Length(Output.Stderr));
  Write(Output.StdoutText);
  Write(Output.StderrText);
  WriteLn(Output.StdoutText(TEncoding.ASCII).Contains('?'));

  // Without Input the standard input is the null device, so cat ends at once.
  Output := TCommand.Create(ProgramName).Arg('cat').Output;
  WriteLn(Output.Status.Success, ' [', Output.StdoutText, ']');

  Output := TCommand.Create(ProgramName).Arg('cat').Input('text ✓').Output;
  WriteLn(Output.StdoutText);
  Output := TCommand.Create(ProgramName).Arg('cat').Input(Bytes([65, 0, 66])).Output;
  WriteLn(Length(Output.Stdout), ' ', Output.Stdout[1]);
  Output := TCommand.Create(ProgramName).Arg('cat').Input('é', TEncoding.Unicode).Output;
  WriteLn(Length(Output.Stdout), ' ', Output.StdoutText(TEncoding.Unicode));
  Output := TCommand.Create(ProgramName).Arg('cat').Input('').Output;
  WriteLn(Output.Status.Success, ' ', Length(Output.Stdout));

  // Invalid UTF-8 becomes U+FFFD.
  Output := TCommand.Create(ProgramName).Arg('cat').Input(Bytes([$61, $FF, $62])).Output;
  WriteLn(Output.StdoutText = 'a'#$FFFD'b');

  // A stream set explicitly is kept: it is not captured.
  Output := TCommand.Create(ProgramName).Args(['out=dropped', 'err=kept'])
    .Stdout(TStdio.Null).Output;
  WriteLn(Length(Output.Stdout), ' ', Output.StderrText.Trim);

  // A child that exits without reading its input is not an error.
  Output := TCommand.Create(ProgramName).Arg('exit=0').Input(StringOfChar('x', 300000)).Output;
  WriteLn(Output.Status.Success);

  Output := TCommand.Create(ProgramName).Args(['err=bad', 'exit=4']).Output(False);
  WriteLn(Output.Status.ToString, ' ', Output.StderrText.Trim);

  try
    TCommand.Create(ProgramName).Arg('cat').Input('x').Stdin(TStdio.Null).Output;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
