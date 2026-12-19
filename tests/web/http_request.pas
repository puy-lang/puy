program HttpRequest;

// The request THTTPClient builds in the browser: Accept, Content-Type, CustomHeaders, the
// caller's headers and the user name and password of the URL are sent; the headers the browser
// does not let a page set (Cookie, Proxy-Authorization, User-Agent) are left out; the body of a
// string and of a stream that cannot seek is sent whole. A header value goes as UTF-8.

uses
  System.SysUtils,
  System.Classes,
  Puy.Net.Http,
  Puy.Net.HttpClient;

type
  // A stream that cannot seek, read in small pieces
  TPieces = class(TStream)
  private
    FLeft: Integer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TPieces.Create;
begin
  inherited Create;
  FLeft := 3;
end;

function TPieces.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TPieces.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FLeft = 0 then
    Exit(0);
  Buffer[Offset] := Ord('a') + FLeft;
  Dec(FLeft);
  Result := 1;
end;

function TPieces.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('read-only');
end;

function TPieces.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('cannot seek');
end;

begin
  var Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  var Client := THTTPClient.Create;
  Client.Accept := 'text/plain';
  Client.ContentType := 'text/x-puy';
  Client.CustomHeaders['X-Custom'] := 'c1';
  var Headers := THttpHeaders.Create;
  Headers.Add('Cookie', 'a=1');
  Headers.Add('Proxy-Authorization', 'Basic eA==');
  Headers.Add('User-Agent', 'mine');
  Write(Client.Post(Base + '/echo', 'héllo', Headers).ContentAsString);
  var URL := StringReplace(Base, 'http://', 'http://user:pa%20ss@', []);
  Write(Client.Put(URL + '/echo', TStream(TPieces.Create)).ContentAsString);
  Headers := THttpHeaders.Create;
  Headers.Add('X-Custom', 'ü');
  Write(Client.Delete(Base + '/echo', Headers).ContentAsString);
end.
