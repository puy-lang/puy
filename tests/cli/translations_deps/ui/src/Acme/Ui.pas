unit Acme.Ui;

interface

uses
  System.SysUtils, Puy.Translations;

resourcestring
  SOk = 'OK';
  SCancel = 'Cancel';

function Files(N: Integer): string;

implementation

function Files(N: Integer): string;
begin
  Result := Format(TrN('%d file', '%d files', N), [N]);
end;

end.
