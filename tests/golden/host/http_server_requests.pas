// puy-test: clock=1795178096000000000, random=12345
program HttpServerRequests;

// ServeConnection on a connection in memory: the parts of a request the handler sees,
// persistent connections (pipelined requests, HTTP/1.0 keep-alive, Connection: close), the
// absolute and asterisk forms of the target, and an unread body dropped before the next
// request.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer;

type
  // A connection in memory: reads the bytes given to Create, keeps the bytes written.
  TDuplex = class(TStream)
  private
    FInput: TBytesStream;
    FOutput: TBytesStream;
  public
    constructor Create(const Input: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    function Output: string;
  end;

constructor TDuplex.Create(const Input: string);
begin
  inherited Create;
  FInput := TBytesStream.Create(TEncoding.UTF8.GetBytes(Input));
  FOutput := TBytesStream.Create;
end;

function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInput.Read(Buffer, Offset, Count);
end;

function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FOutput.Write(Buffer, Offset, Count);
end;

function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TDuplex.Output: string;
begin
  Result := TEncoding.UTF8.GetString(FOutput.Bytes, 0, FOutput.Size);
end;

// Serves Input on a connection in memory and prints what the server wrote, a line per line
// of the answer.
procedure Serve(const Server: THttpServer; const Input: string);
begin
  var Connection := TDuplex.Create(Input);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  if Text = '' then
    WriteLn('(no answer)')
  else
    WriteLn(StringReplace(Text, #13#10, '|'#10, [TReplaceFlag.rfReplaceAll]));
  WriteLn('--');
end;

function Describe(const Request: THttpServerRequest): string;
begin
  var Version := 'HTTP/1.1';
  if Request.Version = THttpVersion.Http10 then
    Version := 'HTTP/1.0';
  Result := Request.Method + ' target=' + Request.Target + ' path=' + Request.Path +
    ' query=' + Request.Query + ' ' + Version + ' host=' + Request.Headers.Value('Host') +
    ' remote=' + Request.RemoteEndPoint.ToString + ' local=' + Request.LocalEndPoint.ToString +
    ' tls=' + BoolToStr(Request.IsTls, True) + #10 +
    'a=' + Request.QueryParam('a') + ' b=' + Request.QueryParam('b') + ' c=' +
    Request.QueryParam('c') + ' none=' + Request.QueryParam('none') + #10 +
    'body=' + Request.ContentAsString;
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Describe(Request));
      if Request.Path = '/bye' then
        Result.WithHeader('Connection', 'close');
    end);

  // Three requests on one connection, the second sent in the same bytes as the first; the
  // client closes after the third.
  Serve(Server,
    'GET /a%20b/%E6%97%A5?a=1&b=x+y%21&a=2&c&bad=%zz HTTP/1.1'#13#10'Host: example.test'#13#10#13#10 +
    'POST /form HTTP/1.1'#13#10'Host: h'#13#10'Content-Length: 5'#13#10#13#10'hello' +
    'PUT /chunked HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: chunked'#13#10#13#10 +
    '3'#13#10'abc'#13#10'2'#13#10'de'#13#10'0'#13#10#13#10);

  // The absolute form and the asterisk form of the target.
  Serve(Server, 'GET http://example.test:8080/x%2Fy?a=z HTTP/1.1'#13#10'Host: other'#13#10#13#10 +
    'GET https://example.test HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'OPTIONS * HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);

  // HTTP/1.0: closes after the answer unless the client asks to keep the connection.
  Serve(Server, 'GET /old HTTP/1.0'#13#10#13#10'GET /never HTTP/1.0'#13#10#13#10);
  Serve(Server, 'GET /kept HTTP/1.0'#13#10'Connection: keep-alive'#13#10#13#10 +
    'GET /second HTTP/1.0'#13#10#13#10);

  // The handler closes the connection with Connection: close; the next request is not read.
  Serve(Server, 'GET /bye HTTP/1.1'#13#10'Host: h'#13#10#13#10'GET /never HTTP/1.1'#13#10'Host: h'#13#10#13#10);

  // A body the handler does not read is read and dropped before the next request.
  var Quiet := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Request.Method + ' ' + Request.Path);
    end);
  Serve(Quiet, 'POST /skip HTTP/1.1'#13#10'Host: h'#13#10'Content-Length: 3'#13#10#13#10'xyz' +
    'GET /next HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);

  // Nothing at all, and a blank line before the request.
  Serve(Quiet, '');
  Serve(Quiet, #13#10'GET /after-blank HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);
end.
