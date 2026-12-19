// puy-test: clock=1795178096000000000, random=12345
program HttpServerRequestCredentials;

// The helpers that read credentials off a request (Cookie and BearerToken) on the forms of
// their headers, and the protected constructor CreateFromHead that makes a request from a head
// read without THttpServer.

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

  // A request of a server of another protocol, made from a head it read.
  THeadRequest = class(THttpServerRequest)
  public
    constructor Create(const Head: THttpRequestHead; const Connection: TStream);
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

constructor THeadRequest.Create(const Head: THttpRequestHead; const Connection: TStream);
begin
  inherited CreateFromHead(Head, Connection);
end;

// Serves one request with Headers and prints the body of the answer.
procedure Serve(const Server: THttpServer; const Headers: string);
begin
  var Connection := TDuplex.Create('GET / HTTP/1.1'#13#10'Host: a'#13#10 + Headers +
    'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  WriteLn(Copy(Text, Pos(#13#10#13#10, Text) + 4, MaxInt));
end;

// Reads the head of Input and makes a request of it with CreateFromHead.
procedure FromHead(const Input: string);
begin
  var Connection := TDuplex.Create(Input);
  var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  try
    var Request: THttpServerRequest := THeadRequest.Create(Head, Connection);
    WriteLn(Request.Method, ' path=', Request.Path, ' query=', Request.Query, ' a=',
      Request.QueryParam('a'), ' as=[', string.Join(',', Request.QueryParams('a')), '] remote=', Request.RemoteEndPoint.ToString, ' local=',
      Request.LocalEndPoint.ToString, ' tls=', Request.IsTls, ' id=[', Request.Id, '] body=[',
      Request.ContentAsString, '] bearer=', Request.BearerToken);
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ' ', E.StatusCode, ': ', E.Message);
  end;
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('sid=[' + Request.Cookie('sid') + '] theme=[' +
        Request.Cookie('theme') + '] SID=[' + Request.Cookie('SID') + '] bearer=[' +
        Request.BearerToken + ']');
    end);

  WriteLn('-- Cookie');
  Serve(Server, '');
  Serve(Server, 'Cookie: sid=abc'#13#10);
  // Spaces and tabs around the pairs and the =, the first of two, names with case
  Serve(Server, 'Cookie: theme=dark;  sid = x1 ;'#9'sid=x2; SID=upper'#13#10);
  // Two Cookie headers; a pair without = and an empty pair are skipped
  Serve(Server, 'Cookie: flag; ;theme='#13#10'Cookie: sid=second'#13#10);
  // The value as sent: quotes kept, nothing decoded, = after the first kept
  Serve(Server, 'Cookie: sid="q%20v"; theme=a=b'#13#10);

  WriteLn('-- BearerToken');
  Serve(Server, 'Authorization: Bearer mF_9.B5f-4.1JqM'#13#10);
  Serve(Server, 'Authorization:   bearer'#9'  tok  '#13#10);
  Serve(Server, 'Authorization: Basic YTpi'#13#10);
  Serve(Server, 'Authorization: Bearer'#13#10);
  Serve(Server, 'Authorization: Bearer   '#13#10);
  Serve(Server, 'Authorization: Bearertok'#13#10);
  Serve(Server, 'Authorization: Bearer one'#13#10'Authorization: Bearer two'#13#10);

  WriteLn('-- CreateFromHead');
  FromHead('GET /chat%20room?a=1 HTTP/1.1'#13#10'Host: a'#13#10'Authorization: Bearer t'#13#10#13#10);
  FromHead('GET http://a/x?a=2 HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  // QueryParams: every pair named a, in order; a pair that cannot be decoded is skipped
  FromHead('GET /q?a=1&b=0&a=%zz&a=x+y&a HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  FromHead('GET /bad%zz HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  FromHead('GET * HTTP/1.1'#13#10'Host: a'#13#10#13#10);
end.
