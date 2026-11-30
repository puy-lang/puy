// puy-test: native-only, test-child
program ProcessOutputLarge;

// Output and Communicate move megabytes through all three pipes at once without a deadlock.
uses
  System.SysUtils, Puy.Process;

function Count(const Bytes: TBytes; Value: Byte): Integer;
begin
  Result := 0;
  for var B in Bytes do
    if B = Value then
      Inc(Result);
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  // The child fills the standard error before it writes the standard output.
  var Output := TCommand.Create(ProgramName).Arg('spew=1048576').Output;
  WriteLn(Length(Output.Stdout), ' ', Count(Output.Stdout, Ord('o')), ' ', Count(Output.Stdout, 10));
  WriteLn(Length(Output.Stderr), ' ', Count(Output.Stderr, Ord('e')));

  // cat echoes its input while it reads it, so the input and output must flow together.
  var Input: TBytes;
  SetLength(Input, 3000000);
  for var I := 0 to High(Input) do
    Input[I] := I mod 251;
  Output := TCommand.Create(ProgramName).Arg('cat').Input(Input).Output;
  var Same := Length(Output.Stdout) = Length(Input);
  if Same then
    for var I := 0 to High(Input) do
      if Output.Stdout[I] <> Input[I] then
      begin
        Same := False;
        Break;
      end;
  WriteLn(Output.Status.Success, ' ', Length(Output.Stdout), ' ', Same);

  var Child := TCommand.Create(ProgramName).Args(['cat', 'spew=200000'])
    .Stdin(TStdio.Pipe).Stdout(TStdio.Pipe).Stderr(TStdio.Pipe).Spawn;
  Output := Child.Communicate(Input);
  WriteLn(Output.Status.Success, ' ', Length(Output.Stdout), ' ', Length(Output.Stderr));
end.
