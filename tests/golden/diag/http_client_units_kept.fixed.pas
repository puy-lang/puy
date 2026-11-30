program HttpClientUnitsKept;

// The E3023 fix keeps the comments around an item it removes, after the item and before the
// last item, and is not offered for an item with `in` (W0006 removes that first).

uses
  Puy.Net.HttpClient,
  // the client
  System.SysUtils,
  Puy.Net.Http
  // the component
  ;

begin
end.
