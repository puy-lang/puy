// puy-test: native-only, test-child
program RemoteChannelChild;

// TRemoteChannel<T> over the standard input and output of a child process. The child copies
// its input back, so the values sent come back, and the for-in ends when the child copies the
// end of messages.
uses
  System.SysUtils, System.Classes, Puy.Process, Puy.IO.Channels, Puy.Tasks;

type
  TPoint = record
    X: Integer;
    Y: Integer;
    Tag: string;
  end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Cat := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.Pipe).Stdout(TStdio.Pipe)
    .Spawn;
  var Points := TRemoteChannel<TPoint>.Create(Cat.Stdout, Cat.Stdin);
  // The child copies while this side writes, so a task sends while the main task reads.
  var Sender := TTask.Future(
    procedure
    begin
      for var I := 1 to 3 do
      begin
        var P := Default(TPoint);
        P.X := I;
        P.Y := I * I;
        P.Tag := StringOfChar('p', I * 20000);
        Points.Send(P);
      end;
      Points.Close;
    end);
  for var P in Points do
    WriteLn('point ', P.X, ' ', P.Y, ' ', Length(P.Tag));
  Sender.Wait;
  WriteLn('cat: ', Cat.Wait.Success);
end.
