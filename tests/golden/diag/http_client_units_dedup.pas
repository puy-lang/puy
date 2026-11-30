program HttpClientUnitsDedup;

// The E3023 fix removes an item whose units the `uses` already names (with the `,` after it),
// and is not offered for an item with an alias.

uses
  System.Net.HttpClient, Puy.Net.HttpClient, System.Net.URLClient as U;

var
  Client: THTTPClient;

begin
  Client := THTTPClient.Create;
end.
