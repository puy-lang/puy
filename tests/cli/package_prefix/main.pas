// `Acme.Json` and `Acme.Json.Reader` are under the prefix; `Helpers` and
// `Acme.JsonX.Extra` are not
program Main;

uses Acme.Json, Acme.Json.Reader, Helpers, Acme.JsonX.Extra;

begin
  WriteLn(Version, ' ', ReaderName, ' ', HelperName, ' ', ExtraName)
end.
