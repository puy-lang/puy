program HttpClientUnitsKept;

// The E3023 fix keeps the comments around an item it removes, after the item and before the
// last item, and is not offered for an item with `in` (W0006 removes that first).

uses
  Puy.Net.HttpClient,
  System.Net.HttpClient, // the client
  System.SysUtils,
  System.Net.URLClient in 'URLClient.pas',
  // the component
  System.Net.HttpClientComponent;

begin
end.
