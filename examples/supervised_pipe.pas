program SupervisedPipe;

// Two parts of one program, started and watched by a supervisor, that talk to each other over a
// named pipe (pipe:).
// TSupervisedChild.CreateRole starts this same program again with a role. The "tally" part
// listens on the pipe with TTransport.Listen, the "feeder" part dials it with TTransport.Dial
// (trying again until the tally listens), and a typed channel, TRemoteChannel<TWordCount>, runs
// over the connection both ways: the feeder sends words, the tally answers with the counts.
// The supervisor reads what the parts print line by line, through OnLine.
//
// The address is a string, so the same parts can talk over tcp://, unix: or ws:// instead,
// with no other change. Where this program cannot be started again (a program read from
// standard input, or a host that runs no processes), the two parts run as tasks of this process,
// over a loopback TCP connection (such a host may have no named pipes either).

uses
  Puy.IO.Channels,
  Puy.Net.Transport,
  Puy.OS,
  Puy.Process,
  Puy.Tasks,
  Puy.Workers,
  System.Generics.Collections,
  System.SysUtils;

type
  TWordCount = record
    Word: string;
    Count: Integer;
  end;

function WordCount(const Word: string; Count: Integer): TWordCount;
begin
  Result := Default(TWordCount);
  Result.Word := Word;
  Result.Count := Count;
end;

// The tally: counts the words that come until the feeder closes, then sends the counts back.
function RunTally(const Listener: IStreamListener): string;
begin
  var Channel := TRemoteChannel<TWordCount>.Create(Listener.AcceptStream(20000));
  Listener.Close;
  var Counts := TDictionary<string, Integer>.Create;
  try
    for var W in Channel do
    begin
      var Seen := 0;
      Counts.TryGetValue(W.Word, Seen);
      Counts.AddOrSetValue(W.Word, Seen + W.Count);
    end;
    var Words := Counts.Keys.ToArray;
    TArray.Sort<string>(Words);
    for var Word in Words do
      Channel.Send(WordCount(Word, Counts[Word]));
    Channel.Close;
    Result := 'counted ' + IntToStr(Length(Words)) + ' different words';
  finally
    Counts.Free;
  end;
end;

// The feeder: sends the words of a text, then reads the counts back.
function RunFeeder(const Address: string): string;
begin
  // The tally may not listen yet: try again until it does
  var Channel: TRemoteChannel<TWordCount> := nil;
  for var Attempt := 1 to 200 do
    try
      Channel := TRemoteChannel<TWordCount>.Create(TTransport.Dial(Address));
      Break;
    except
      on EInOutError do
        Sleep(50);
    end;
  if Channel = nil then
    raise EInOutError.Create('the tally never listened on ' + Address);
  var Text := 'the cat saw the dog and the dog saw the cat';
  for var Word in Text.Split([' ']) do
    Channel.Send(WordCount(Word, 1));
  // The tally's for-in loop ends here
  Channel.Close;
  Result := '';
  for var W in Channel do
    Result := Result + ' ' + W.Word + '=' + IntToStr(W.Count);
  Result := 'got' + Result;
end;

// The main part, where processes can be started: supervises the two parts until both end.
procedure Supervise(const Address: string);
begin
  var Lines := TList<string>.Create;
  try
    var Supervisor := TSupervisor.Create;
    var Roles: TArray<string> := ['tally', 'feeder'];
    for var Role in Roles do
    begin
      var Child := TSupervisedChild.CreateRole(Role, Role, [Address]);
      // Both parts finish their job and end; a real service would restart on failure
      Child.Restart := TRestartPolicy.Never;
      Child.Output := TChildOutput.Callback;
      Child.OnLine :=
          procedure(Name: string; IsStderr: Boolean; Line: string)
          begin
            Lines.Add(Name + ': ' + Line);
          end;
      Supervisor.Add(Child);
    end;
    Supervisor.Run;
    // The two parts print in any order
    Lines.Sort;
    for var Line in Lines do
      WriteLn(Line);
    for var Info in Supervisor.Status do
      WriteLn(Info.Name, ' ended: ', Info.LastExit.ToString);
  finally
    Lines.Free;
  end;
end;

// The main part, where processes cannot be started: the same two parts as tasks, over a loopback
// TCP connection on a port the OS picks.
procedure RunInTasks;
begin
  var Listener := TTransport.Listen('tcp://127.0.0.1:0');
  WriteLn('the parts talk over a loopback TCP connection (tcp:)');
  var Tally := TTask.Future<string>(
    function: string
    begin
      Result := RunTally(Listener);
    end
  );
  var Feeder := TTask.Future<string>(
    function: string
    begin
      Result := RunFeeder(Listener.Address);
    end
  );
  WriteLn('feeder: ', Feeder.Value);
  WriteLn('tally: ', Tally.Value);
end;

begin
  if TAppWorker.Role = 'tally' then
  begin
    WriteLn(RunTally(TTransport.Listen(ParamStr(1))));
    Exit;
  end;
  if TAppWorker.Role = 'feeder' then
  begin
    WriteLn(RunFeeder(ParamStr(1)));
    Exit;
  end;

  try
    TCommand.CreateSelf;
  except
    on ENotSupportedException do
    begin
      WriteLn('this host cannot start the parts; running them as tasks of this process');
      RunInTasks;
      Exit;
    end;
  end;
  // A name of its own, so that two copies of the example do not meet
  var Address := 'pipe:supervised-pipe-' + IntToStr(GetProcessId);
  WriteLn('the parts talk over a named pipe (pipe:)');
  Supervise(Address);
end.
