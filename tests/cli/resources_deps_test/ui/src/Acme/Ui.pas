unit Acme.Ui;

interface

function Render: string;

implementation

uses Puy.Resources;

function Render: string;
begin
  Result := TResources.ReadAllText('templates/page.html') + ' ' + TResources.ReadAllText('templates/footer.html');
end;

end.
