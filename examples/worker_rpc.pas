program WorkerRpc;

// Hands jobs to a worker process and calls it like a function.
// TAppWorker.Start('counter') starts this same program again with the role "counter" and
// connects the two over a private named pipe. Each side puts a TRpcEndpoint on the connection:
// the worker registers "count" and serves it, and the main part calls it with
// Call<TCountRequest, TCountResult> from several tasks at once. An exception in the worker's
// handler comes back as ERemoteError, with the class name of the original exception.
//
// The worker shares no variables with the main part, only the messages: a crash in it does not
// take the main part down, and the main part waits for its exit code. Where this program cannot
// be started again (a program read from standard input, or a host that runs no processes), the
// worker runs in a task of this process instead, over a loopback TCP connection.

uses
  Puy.IO.Messages,
  Puy.IO.Rpc,
  Puy.Net.Transport,
  Puy.Tasks,
  Puy.Workers,
  System.SysUtils;

type
  TCountRequest = record
    Name: string;
    Text: string;
  end;

  TCountResult = record
    Name: string;
    Lines: Integer;
    Words: Integer;
    CountedBy: string;
  end;

// The worker's job: count the lines and words of a text.
function Count(R: TCountRequest): TCountResult;
begin
  if R.Text = '' then
    raise EArgumentException.Create('the text of ' + R.Name + ' is empty');
  Result := Default(TCountResult);
  Result.Name := R.Name;
  var Lines := R.Text.Split([#10]);
  Result.Lines := Length(Lines);
  for var L in Lines do
    Inc(Result.Words, Length(L.Split([' '])));
  // Empty in the main part, "counter" in a worker process
  Result.CountedBy := TAppWorker.Role;
end;

// The worker's side of the connection: answers until the main part closes its endpoint.
procedure ServeJobs(const Connection: IMessageConnection);
begin
  var Endpoint := TRpcEndpoint.Create(Connection);
  Endpoint.Register<TCountRequest, TCountResult>('count', Count);
  Endpoint.Serve;
end;

function Request(const Name, Text: string): TCountRequest;
begin
  Result := Default(TCountRequest);
  Result.Name := Name;
  Result.Text := Text;
end;

const
  Texts: array[0..2] of string = (
    'the quick brown fox' + #10 + 'jumps over the lazy dog',
    'one line',
    'a' + #10 + 'b c' + #10 + 'd e f'
  );

begin
  if TAppWorker.Role = 'counter' then
  begin
    ServeJobs(TAppWorker.Parent);
    Exit;
  end;

  var Worker: TAppWorker := nil;
  var InProcess: ITask := nil;
  var Connection: IMessageConnection;
  try
    Worker := TAppWorker.Start('counter');
    Connection := Worker.Connection;
    WriteLn('started a worker process');
  except
    on ENotSupportedException do
    begin
      WriteLn('this host cannot start a worker; running it in a task of this process');
      var Listener := TTransport.Listen('tcp://127.0.0.1:0');
      InProcess := TTask.Future(
        procedure
        begin
          var Accepted := Listener.AcceptStream;
          Listener.Close;
          ServeJobs(TMessageStream.Create(Accepted));
        end
      );
      Connection := TMessageStream.Create(TTransport.Dial(Listener.Address));
    end;
  end;

  var Endpoint := TRpcEndpoint.Create(Connection);
  // Serve reads the answers to the calls, so it runs while the tasks call
  var Serving := TTask.Future(
    procedure
    begin
      Endpoint.Serve;
    end
  );

  // Three calls at once; each waits for its own answer
  var Calls: TArray<IFuture<TCountResult>>;
  SetLength(Calls, Length(Texts));
  for var I := 0 to High(Texts) do
  begin
    var Job := Request('text ' + IntToStr(I + 1), Texts[I]);
    Calls[I] := TTask.Future<TCountResult>(
      function: TCountResult
      begin
        Result := Endpoint.Call<TCountRequest, TCountResult>('count', Job);
      end
    );
  end;
  for var Call in Calls do
  begin
    var R := Call.Value;
    var By := R.CountedBy;
    if By = '' then
      By := 'the main part';
    WriteLn(R.Name, ': ', R.Lines, ' lines, ', R.Words, ' words (counted by ', By, ')');
  end;

  // The handler's exception, sent back
  try
    Endpoint.Call<TCountRequest, TCountResult>('count', Request('nothing', ''));
  except
    on E: ERemoteError do
      WriteLn('remote error: ', E.RemoteClassName, ': ', E.Message);
  end;

  // Says that no more calls come: the worker's Serve returns, then this side's
  Endpoint.Close;
  Serving.Wait;
  if Worker <> nil then
  begin
    Worker.Wait;
    WriteLn('the worker ended with exit code ', Worker.ExitCode);
  end
  else
  begin
    InProcess.Wait;
    WriteLn('the worker task ended');
  end;
end.
