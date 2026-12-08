// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientPool;

// The pool of THTTPClient: requests in a row share one connection; a request with
// Connection: close and a response left unread do not give theirs back; at most four idle
// connections per host stay; one idle for more than 90 seconds is not used again; a pooled
// connection the server closed is replaced for an idempotent request (a PUT sends its body again
// from where it started) and fails a POST.

uses
  System.SysUtils, System.Classes, System.Generics.Collections, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Net.HttpClient, Puy.Tasks;

var
  Seen: TList<Integer>;

// The connection a request came on, as the server saw it: #1 for the first one, and so on;
// then the body, if any.
function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Port := Request.RemoteEndPoint.Port;
  var Index := Seen.IndexOf(Port);
  if Index < 0 then
  begin
    Seen.Add(Port);
    Index := Seen.Count - 1;
  end;
  var Text := '#' + IntToStr(Index + 1) + ' ' + Request.Path;
  var Body := Request.ContentAsString;
  if Body <> '' then
    Text := Text + ' body=' + Body;
  Result := THttpServerResponse.Text(Text);
end;

function Start(IdleTimeout: Integer; out Running: IFuture<Boolean>): string;
begin
  var Options := THttpServerOptions.Default;
  Options.IdleTimeout := IdleTimeout;
  var Server := THttpServer.Create(Handle, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Running := TTask.Future<Boolean>(
    function: Boolean
    begin
      Server.Run;
      Result := True;
    end);
  Result := 'http://' + Server.LocalEndPoints[0].ToString;
end;

procedure Stop(const Running: IFuture<Boolean>);
begin
  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
    begin
    end;
  end;
end;

begin
  Seen := TList<Integer>.Create;
  var Running: IFuture<Boolean>;
  var Base := Start(-1, Running);
  var Client := THTTPClient.Create;

  WriteLn('-- in a row');
  WriteLn(Client.Get(Base + '/a').ContentAsString);
  WriteLn(Client.Get(Base + '/b').ContentAsString);
  WriteLn(Client.Post(Base + '/c', 'body').ContentAsString);

  WriteLn('-- Connection: close');
  var Close := THttpHeaders.Create;
  Close.Add('Connection', 'close');
  WriteLn(Client.Get(Base + '/close', Close).ContentAsString);
  WriteLn(Client.Get(Base + '/after-close').ContentAsString);

  WriteLn('-- a response left unread');
  var Unread := Client.OpenStream('GET', Base + '/unread');
  Unread := nil;
  WriteLn(Client.Get(Base + '/after-unread').ContentAsString);
  var Closed := Client.OpenStream('GET', Base + '/closed');
  Closed.ContentStream.Close;
  WriteLn(Client.Get(Base + '/after-closed').ContentAsString);

  WriteLn('-- six at once, four kept');
  var Open: TArray<IHTTPResponse>;
  SetLength(Open, 6);
  for var I := 0 to 5 do
    Open[I] := Client.OpenStream('GET', Base + '/many' + IntToStr(I));
  for var I := 0 to 5 do
    WriteLn(Open[I].ContentAsString);
  for var I := 0 to 4 do
    Open[I] := Client.OpenStream('GET', Base + '/again' + IntToStr(I));
  for var I := 0 to 4 do
    WriteLn(Open[I].ContentAsString);

  WriteLn('-- idle for 90 seconds, then for longer');
  Sleep(90000);
  WriteLn(Client.Get(Base + '/after-90s').ContentAsString);
  Sleep(90001);
  WriteLn(Client.Get(Base + '/after-90.001s').ContentAsString);
  Stop(Running);

  WriteLn('-- the server closed an idle connection');
  Seen.Clear;
  Base := Start(1000, Running);
  WriteLn(Client.Get(Base + '/first').ContentAsString);
  Sleep(2000);
  WriteLn(Client.Get(Base + '/get-again').ContentAsString);
  Sleep(2000);
  WriteLn(Client.Delete(Base + '/delete-again').ContentAsString);
  Sleep(2000);
  var Seekable := TBytesStream.Create(TEncoding.UTF8.GetBytes('skip:sent twice'));
  Seekable.Position := 5;
  WriteLn(Client.Put(Base + '/put-again', Seekable).ContentAsString);
  Sleep(2000);
  try
    Client.Post(Base + '/post-again', 'body');
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(Client.Post(Base + '/post-new', 'body').ContentAsString);
  Stop(Running);
  Seen.Free;
end.
