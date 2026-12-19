program Guestbook;

// A guestbook served over HTTP until it is stopped: Stop in the Playground, which opens its pages
// in the preview ("Open port 8080"), or Ctrl+C with puy run, which serves them on
// http://localhost:8080/. It shows THttpServer with a page, a form, a redirect, JSON and
// server-sent events:
//
//   /              the page: the messages, a form to sign the book and a clock
//   POST /sign     adds the message of the form, then sends the browser back to / (303)
//   /api/messages  the messages as JSON
//   /clock         the time every second, as server-sent events that the page shows
//
// The page refers to the others with relative URLs (sign, api/messages, clock), so it works
// under any folder, such as the preview's. The server writes a line for each request.

uses
  Puy.Net.EventStream,
  Puy.Net.Http,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  System.Classes,
  System.JSON,
  System.NetEncoding,
  System.SysUtils;

const
  Port = 8080;
  // The page; ~MESSAGES~ is where the messages go. Its script shows the events of /clock
  PageTemplate = '''
    <!DOCTYPE html>
    <html lang="en">
    <head><meta charset="utf-8"><title>Guestbook</title></head>
    <body>
    <h1>Guestbook</h1>
    <p>The time on the server: <span id="clock">...</span></p>
    <ul id="messages">
    ~MESSAGES~</ul>
    <form method="post" action="sign">
      <label>Name <input name="name" required></label>
      <label>Message <input name="text" required></label>
      <button>Sign</button>
    </form>
    <p><a href="api/messages">The messages as JSON</a></p>
    <script>
    const clock = document.getElementById("clock");
    new EventSource("clock").addEventListener("tick", (e) => { clock.textContent = e.data; });
    </script>
    </body>
    </html>
    ''';

type
  TBook = class(TRefObject)
  private
    FNames: TStringList;
    FTexts: TStringList;
    function Page: THttpServerResponse;
    function Sign(const Request: THttpServerRequest): THttpServerResponse;
    function Messages: THttpServerResponse;
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

// The value of the field Name of a form sent as application/x-www-form-urlencoded, or ''.
function FormField(const Body, Name: string): string;
begin
  Result := '';
  for var Pair in Body.Split(['&']) do
  begin
    var At := Pair.IndexOf('=');
    if (At > 0) and (TURI.URLDecode(Pair.Substring(0, At), True) = Name) then
      Exit(TURI.URLDecode(Pair.Substring(At + 1), True));
  end;
end;

constructor TBook.Create;
begin
  inherited Create;
  FNames := TStringList.Create;
  FTexts := TStringList.Create;
  FNames.Add('Puy');
  FTexts.Add('Welcome! Sign the book with the form below.');
end;

destructor TBook.Destroy;
begin
  FNames.Free;
  FTexts.Free;
  inherited;
end;

function TBook.Page: THttpServerResponse;
begin
  var Html := TNetEncoding.HTML;
  var List := '';
  for var I := 0 to FNames.Count - 1 do
    List := List +
        Format('<li><b>%s</b>: %s</li>', [Html.Encode(FNames[I]), Html.Encode(FTexts[I])]) + #10;
  Result := THttpServerResponse.Html(PageTemplate.Replace('~MESSAGES~', List) + #10);
end;

function TBook.Sign(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Body := Request.ContentAsString;
  var Name := FormField(Body, 'name').Trim;
  var Text := FormField(Body, 'text').Trim;
  if (Name = '') or (Text = '') then
    Exit(THttpServerResponse.Text('the name and the message must not be empty', 400));
  FNames.Add(Name);
  FTexts.Add(Text);
  // Back to the page, which the browser asks for with GET (Post/Redirect/Get)
  Result := THttpServerResponse.Redirect('/', 303);
end;

function TBook.Messages: THttpServerResponse;
begin
  var List := TJSONArray.Create;
  for var I := 0 to FNames.Count - 1 do
  begin
    var Item := TJSONObject.Create;
    Item.AddPair('name', FNames[I]);
    Item.AddPair('text', FTexts[I]);
    List.AddElement(Item);
  end;
  Result := THttpServerResponse.Text(List.ToJSON).WithHeader('Content-Type', 'application/json');
end;

// The time every second until the browser goes away (its next write fails and ends the procedure)
function Clock: THttpServerResponse;
begin
  Result :=
      THttpServerResponse.EventStream(
        procedure(Writer: TEventStreamWriter)
        begin
          while True do
          begin
            Writer.Send(FormatDateTime('hh:nn:ss', Now), 'tick');
            Sleep(1000);
          end;
        end
      );
end;

function TBook.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/' then
    Exit(Page);
  if (Request.Path = '/sign') and (Request.Method = 'POST') then
    Exit(Sign(Request));
  if Request.Path = '/api/messages' then
    Exit(Messages);
  if Request.Path = '/clock' then
    Exit(Clock);
  Result := THttpServerResponse.Text('no such page: ' + Request.Path, 404);
end;

begin
  var Book := TBook.Create;
  var Server := THttpServer.Create(Book.Handle);
  Server.OnResponse :=
      procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
      begin
        WriteLn(Format('%s %s -> %d', [Request.Method, Request.Target, Info.Status]));
      end;
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  WriteLn('serving on http://localhost:', Port, '/ (stop it to end)');
  // Run serves until SIGINT or SIGTERM (HandleSignals), then lets the requests in progress finish
  // and returns. The Stop of the Playground ends the program instead (as a SIGINT that nothing
  // watches), so it does not write the last line.
  Server.Run;
  WriteLn('server stopped');
end.
