unit Client;

interface

uses Puy.Net.HttpClient;

function Fetch: string;

implementation

uses Puy.Net.Http;

function Fetch: string;
begin
  Result := TURI.Create('http://example.com/a').Host;
end;

end.
