program SseClock;

// A clock over server-sent events (SSE), over the loopback interface.
// The server answers GET /clock with THttpServerResponse.EventStream: every second it sends the
// time as an event of type "tick", with the number of the tick as its ID. The client reads the
// stream with TEventStreamReader. SSE goes one way, from the server to the client, over a plain
// HTTP response, so a browser's EventSource and any HTTP client can read it.
//
// The reader does not reconnect by itself. This client leaves after a few ticks and comes back
// with the ID of the last event it read in the Last-Event-ID header, as a browser does after a
// lost connection, and the server goes on from the next tick.

uses
  Puy.Net.EventStream,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.SysUtils;

const
  // The clock stops after this many ticks, so that the example ends
  LastTick = 3;

function Clock(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path <> '/clock' then
    Exit(THttpServerResponse.Text('not found', 404));
  // A client that comes back says which tick it saw last
  var From := StrToIntDef(Request.Headers.Value('Last-Event-ID'), 0) + 1;
  Result :=
      THttpServerResponse.EventStream(
        procedure(Writer: TEventStreamWriter)
        begin
          // Ask a browser to wait two seconds before it reconnects
          var Hello := TServerSentEvent.Create(
            'the clock starts at tick ' + IntToStr(From),
            'hello'
          );
          Hello.Retry := 2000;
          Writer.Send(Hello);
          for var Tick := From to LastTick do
          begin
            Sleep(1000);
            Writer.Send(FormatDateTime('hh:nn:ss', Now), 'tick', IntToStr(Tick));
          end;
          Writer.Send('the clock stopped', 'bye');
        end
      );
end;

// Reads the clock until the stream ends or Count ticks have come; returns the last event ID.
function Watch(const Url, LastEventId: string; Count: Integer): string;
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  if LastEventId <> '' then
    Http.CustomHeaders['Last-Event-ID'] := LastEventId;
  var Response := Http.OpenStream('GET', Url);
  WriteLn('GET /clock: ', Response.StatusCode, ' ', Response.HeaderValue('Content-Type'));
  var Reader := TEventStreamReader.Create(Response.ContentStream);
  var Ticks := 0;
  for var E in Reader do
  begin
    if E.Event = 'tick' then
    begin
      Inc(Ticks);
      WriteLn('  tick ', E.Id, ': ', E.Data);
    end
    else
      WriteLn('  ', E.Event, ': ', E.Data);
    if Ticks = Count then
      Break;
  end;
  WriteLn('  last event ID ', Reader.LastEventId, ', reconnect after ', Reader.Retry, ' ms');
  Result := Reader.LastEventId;
  // Dropping the response closes the connection; the server's next write fails and ends the
  // procedure that writes the events
end;

begin
  var Server := THttpServer.Create(Clock);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Url := 'http://' + Server.LocalEndPoints[0].ToString + '/clock';
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  WriteLn('watching for two ticks');
  var Last := Watch(Url, '', 2);
  WriteLn('coming back after tick ', Last);
  // Reads to the end of the stream: the clock stops after LastTick
  Watch(Url, Last, MaxInt);

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
