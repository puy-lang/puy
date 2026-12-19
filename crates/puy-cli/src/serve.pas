program PuyServe;

// `puy serve` (docs/spec/serve.md): serves a directory over HTTP or HTTPS with THttpServer and
// THttpFileHandler. The CLI checks the command line and passes, in order: the directory, the
// address to bind, the port, `listing` or `no-listing`, `index-for-missing` or
// `no-index-for-missing`, and for HTTPS the certificate and key files (PEM).

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Net.Sockets, Puy.Net.Tls,
  Puy.Net.Http, Puy.Net.HttpServer;

// Milliseconds with one decimal: 12.3ms.
function Milliseconds(const Span: TTimeSpan): string;
begin
  var Tenths := Span.Ticks div 1000;
  Result := IntToStr(Tenths div 10) + '.' + IntToStr(Tenths mod 10) + 'ms';
end;

// The certificate or key the TLS settings refused, named by its file:
// cannot use the private key `key.pem`: the private key does not match the certificate
function TlsFailure(const Message: string): string;
const
  Certificate = 'TTlsServerOptions.CertificatePem: ';
  Key = 'TTlsServerOptions.PrivateKeyPem: ';
begin
  if Message.StartsWith(Certificate) then
    Result := 'cannot use the certificate `' + ParamStr(6) + '`: ' + Message.Substring(Length(Certificate))
  else if Message.StartsWith(Key) then
    Result := 'cannot use the private key `' + ParamStr(7) + '`: ' + Message.Substring(Length(Key))
  else
    Result := Message;
end;

procedure Fail(const Message: string);
begin
  WriteLn(ErrOutput, 'error: ', Message);
  Halt(1);
end;

begin
  var Directory := ParamStr(1);
  var Address := TIPAddress.Parse(ParamStr(2));
  var Port := Word(StrToInt(ParamStr(3)));
  var Options := THttpFileHandlerOptions.Default;
  Options.Listing := ParamStr(4) = 'listing';
  Options.ServeIndexForMissing := ParamStr(5) = 'index-for-missing';
  // Files that change while the server runs show at the next request.
  Options.CacheControl := 'no-cache';

  if not TDirectory.Exists(Directory) then
    if TFile.Exists(Directory) then
      Fail('cannot serve `' + Directory + '`: not a directory')
    else
      Fail('cannot serve `' + Directory + '`: directory not found');
  var Root := TFilePath(Directory).Resolve.ToString;

  var Https := ParamCount >= 7;
  var Tls := Default(TTlsServerOptions);
  if Https then
    try
      Tls.CertificatePem := TFile.ReadAllText(ParamStr(6));
      Tls.PrivateKeyPem := TFile.ReadAllText(ParamStr(7));
    except
      // The message names the file: cannot read file 'cert.pem': file not found
      on E: EInOutError do
        Fail(E.Message);
    end;

  var Server := THttpServer.Create(THttpFileHandler.Create(Root, Options));
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss', Now), ' ', Request.RemoteEndPoint.ToString, ' ',
        Request.Method, ' ', Request.Target, ' ', Info.Status, ' ', Info.BodyBytes, ' ',
        Milliseconds(Info.Elapsed));
    end;
  try
    if Https then
      Server.ListenTls(TIPEndPoint.Create(Address, Port), Tls)
    else
      Server.Listen(TIPEndPoint.Create(Address, Port));
  except
    on E: ESocketError do
      Fail(E.Message);
    on E: EArgumentException do
      Fail(TlsFailure(E.Message));
    // A target without TLS: TLS is not available on this platform
    on E: ENotSupportedException do
      Fail(E.Message);
  end;
  var Scheme := 'http';
  if Https then
    Scheme := 'https';
  WriteLn(ErrOutput, 'Serving ', Root, ' at ', Scheme, '://', Server.LocalEndPoints[0].ToString, '/');
  // Ctrl+C (SIGINT) and SIGTERM stop the server gracefully; Run then returns.
  Server.Run;
end.
