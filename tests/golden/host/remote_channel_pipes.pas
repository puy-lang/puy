// puy-test: native-only, clock=0
program RemoteChannelPipes;

// TRemoteChannel<T> over two anonymous pipes: a worker task receives jobs with for-in and
// answers on the same channel, both sides close, and a stage that takes an IReceiver<T> and an
// ISender<T> moves values from a remote channel into a local one.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Pipes, Puy.IO.Channels, Puy.Tasks;

type
  TJob = record
    Name: string;
    Size: Integer;
  end;

  TAnswer = record
    Name: string;
    Area: Int64;
  end;

  TMessage = record
    Job: TJob;
    Answer: TAnswer;
  end;

procedure Connect(out A, B: TRemoteChannel<TMessage>);
begin
  var AReader: TPipeReader;
  var BReader: TPipeReader;
  var AWriter: TPipeWriter;
  var BWriter: TPipeWriter;
  TPipe.Create(AReader, BWriter);
  TPipe.Create(BReader, AWriter);
  A := TRemoteChannel<TMessage>.Create(AReader, AWriter);
  B := TRemoteChannel<TMessage>.Create(BReader, BWriter);
end;

function JobMessage(const Name: string; Size: Integer): TMessage;
begin
  Result := Default(TMessage);
  Result.Job.Name := Name;
  Result.Job.Size := Size;
end;

// Moves every value from Source to Target, then closes Target.
procedure Forward(const Source: IReceiver<TMessage>; const Target: ISender<TMessage>);
begin
  for var M in Source do
    Target.Send(M);
  Target.Close;
end;

begin
  var Main: TRemoteChannel<TMessage>;
  var Worker: TRemoteChannel<TMessage>;
  Connect(Main, Worker);

  var Side := Worker;
  var Done := TTask.Future<Integer>(
    function: Integer
    begin
      Result := 0;
      for var M in Side do
      begin
        Inc(Result);
        var Reply := Default(TMessage);
        Reply.Answer.Name := M.Job.Name;
        Reply.Answer.Area := Int64(M.Job.Size) * M.Job.Size;
        Side.Send(Reply);
      end;
      Side.Close;
    end);

  Main.Send(JobMessage('a.png', 3));
  Main.Send(JobMessage('b.png', 400000));
  Main.Send(JobMessage('c.png', 5));
  Main.Close;
  WriteLn('jobs done: ', Done.Value);

  // The worker sent everything before this side reads: the first receive takes all of it into
  // the buffer, and TryReceive hands out the rest without waiting.
  var M := Main.Receive;
  WriteLn(M.Answer.Name, ' ', M.Answer.Area);
  while Main.TryReceive(M) do
    WriteLn(M.Answer.Name, ' ', M.Answer.Area);
  try
    Main.Receive;
  except
    on E: EChannelClosed do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // A stage between a remote channel and a local one.
  Connect(Main, Worker);
  var Local := TChannel<TMessage>.Create(8);
  var Source := Worker;
  var Stage := TTask.Future(
    procedure
    begin
      Forward(Source, Local);
    end);
  var Empty := TChannel<TMessage>.Create(0);
  Empty.Close;
  Forward(Empty, Main);
  Stage.Wait;
  var Count := 0;
  for var Item in Local do
    Inc(Count);
  WriteLn('forwarded from an empty channel: ', Count);

  Connect(Main, Worker);
  Source := Worker;
  Local := TChannel<TMessage>.Create(8);
  Stage := TTask.Future(
    procedure
    begin
      Forward(Source, Local);
    end);
  Main.Send(JobMessage('d.png', 1));
  Main.Send(JobMessage('e.png', 2));
  Main.Close;
  Stage.Wait;
  for var Item in Local do
    WriteLn('forwarded: ', Item.Job.Name, ' ', Item.Job.Size);
end.
