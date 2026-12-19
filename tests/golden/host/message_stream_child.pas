// puy-test: native-only, test-child
program MessageStreamChild;

// TMessageStream over the standard input and output of a child process (a pair of one-way
// streams). A child that copies its input back returns the same messages; a child that
// writes plain text is not a Puy message stream.
uses
  System.SysUtils, System.Classes, Puy.Process, Puy.IO.Messages, Puy.Tasks;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Cat := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.Pipe).Stdout(TStdio.Pipe)
    .Spawn;
  var Conn: IMessageConnection := TMessageStream.Create(Cat.Stdout, Cat.Stdin);
  // The child copies while this side writes, so a task sends while the main task reads: a
  // message larger than the pipe buffers would otherwise fill both pipes and wait forever.
  var Sender := TTask.Future(
    procedure
    begin
      Conn.SendMessage(TEncoding.UTF8.GetBytes('first'));
      var Big: TBytes;
      SetLength(Big, 100000);
      Big[0] := 1;
      Big[High(Big)] := 2;
      Conn.SendMessage(Big);
      Conn.CloseSend;
    end);
  var Message: TBytes;
  while Conn.ReceiveMessage(Message) do
    WriteLn('message (', Length(Message), '): ', Message[0], ' ', Message[High(Message)]);
  Sender.Wait;
  Conn.Close;
  WriteLn('cat: ', Cat.Wait.Success);

  var Plain := TCommand.Create(ProgramName).Arg('out=hello').Stdin(TStdio.Null)
    .Stdout(TStdio.Pipe).Spawn;
  Conn := TMessageStream.Create(Plain.Stdout, TMemoryStream.Create);
  try
    Conn.ReceiveMessage(Message);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Conn.Close;
  WriteLn('plain: ', Plain.Wait.Success);
end.
