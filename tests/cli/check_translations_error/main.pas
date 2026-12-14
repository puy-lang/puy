program Main;

uses Puy.Translations;

resourcestring
  SFiles = '%d files';

begin
  WriteLn(TrN('%d file', '%d files', 2));
end.
