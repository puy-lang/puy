// puy-test: clock=1795178096000000000, random=12345
program HttpServerReject;

// The answers to the requests the server refuses (http.md 5.6): the status of the failure,
// its message as a plain text body and Connection: close. A failure of the body the handler
// lets go is answered the same way. Expect: 100-continue sends 100 Continue when the handler
// reads the body.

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

const
  Close = 'Connection: close'#13#10;

begin
  var Options := THttpServerOptions.Default;
  Options.Limits.MaxStartLine := 40;
  Options.Limits.MaxHeaderCount := 3;
  Options.Limits.MaxBodySize := 8;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/catch' then
      begin
        // The handler may answer a body it could not read; the connection still closes.
        try
          Request.ContentAsBytes;
        except
          on E: EHttpProtocolError do
            Exit(THttpServerResponse.Text('caught ' + IntToStr(E.StatusCode), 422));
        end;
      end;
      if Request.Path = '/ignore' then
        Exit(THttpServerResponse.Text('not read'));
      Result := THttpServerResponse.Text('read ' + Request.ContentAsString);
    end, Options);

  // Requests the server refuses before the handler: the status and the reason, then the close.
  Serve(Server, 'GET / HTTP/1.1'#13#10#13#10'GET / HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET relative HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET /a%zz HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET * HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET http://[::1/ HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'CONNECT example.test:443 HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'PUT / HTTP/1.1'#13#10'Host: h'#13#10'Expect: something'#13#10#13#10);
  Serve(Server, 'PUT / HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: gzip'#13#10#13#10);
  Serve(Server, 'GET / HTTP/2.0'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET /a-target-longer-than-the-limit HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET / HTTP/1.1'#13#10'Host: h'#13#10'A: 1'#13#10'B: 2'#13#10'C: 3'#13#10#13#10);
  Serve(Server, 'POST / HTTP/1.1'#13#10'Host: h'#13#10'Content-Length: 9'#13#10#13#10'123456789');

  // Failures while the handler reads the body: the status of the failure when the handler
  // lets it go, its own answer when it catches it.
  Serve(Server, 'POST / HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: chunked'#13#10#13#10 +
    '5'#13#10'12345'#13#10'5'#13#10'67890'#13#10'0'#13#10#13#10);
  Serve(Server, 'POST / HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: chunked'#13#10#13#10'zz'#13#10);
  Serve(Server, 'POST /catch HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: chunked'#13#10#13#10'zz'#13#10);
  Serve(Server, 'POST / HTTP/1.1'#13#10'Host: h'#13#10'Content-Length: 5'#13#10#13#10'12');

  // Expect: 100-continue: the interim answer goes out when the handler first reads the body;
  // a handler that does not read it answers and the connection closes.
  Serve(Server, 'POST / HTTP/1.1'#13#10'Host: h'#13#10'Expect: 100-Continue'#13#10 +
    'Content-Length: 3'#13#10#13#10'abc' + 'GET / HTTP/1.1'#13#10'Host: h'#13#10 + Close + #13#10);
  Serve(Server, 'POST /ignore HTTP/1.1'#13#10'Host: h'#13#10'Expect: 100-continue'#13#10 +
    'Content-Length: 3'#13#10#13#10'abc');
  Serve(Server, 'POST /ignore HTTP/1.1'#13#10'Host: h'#13#10'Expect: 100-continue'#13#10 +
    'Content-Length: 0'#13#10#13#10'GET / HTTP/1.1'#13#10'Host: h'#13#10 + Close + #13#10);
  Serve(Server, 'POST / HTTP/1.0'#13#10'Expect: 100-continue'#13#10'Content-Length: 3'#13#10#13#10'abc');
end.
