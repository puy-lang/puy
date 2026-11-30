unit Client;

interface

uses System.Net.HttpClient;

function Fetch: string;

implementation

uses System.Net.URLClient;

function Fetch: string;
begin
  Result := TURI.Create('http://example.com/a').Host;
end;

end.
