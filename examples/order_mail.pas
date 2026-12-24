program OrderMail;

// The confirmation of an order as an HTML page and as a plain text mail, from templates of
// Puy.Templates: a layout both kinds of page extend, a part included for each line, filters for
// the numbers, dates and Markdown, and a filter of the program's own.

uses
  Puy.Templates,
  System.Generics.Collections,
  System.SysUtils;

type
  TOrderLine = record
    Name: string;
    Count: Integer;
    Price: Currency;
    function Total: Currency;
  end;

  // The variables of the pages: the public fields and properties
  TOrder = class
  private
    FLines: TList<TOrderLine>;
    function GetTotal: Currency;
  public
    Number: Integer;
    Customer: string;
    Ordered: TDateTime;
    Note: string;
    constructor Create;
    destructor Destroy; override;
    procedure Add(const Name: string; Count: Integer; Price: Currency);
    property Lines: TList<TOrderLine> read FLines;
    property Total: Currency read GetTotal;
  end;

const
  // The templates would normally be files: TTemplateEngine.Create('templates'), or
  // TTemplateFileLoader.Create(TResources.FileSystem, 'templates') for files in the executable
  Layout =
      '<html><head><title>{% block title %}The Tea Shop{% endblock %}</title></head>'#10 +
      '<body>'#10 +
      '{% block body %}{% endblock %}'#10 +
      '</body></html>'#10;

  Page =
      '{% extends "layout.html" %}'#10 +
      '{% block title %}Order {{ number }} - {{ block.super }}{% endblock %}'#10 +
      '{% block body %}<h1>Thank you, {{ customer }} {{ number|badge }}</h1>'#10 +
      '<ul>'#10 +
      '{% for line in lines %}{% cycle "odd" "even" as parity silent %}{% include "line.html" %}'#10 +
      '{% endfor %}</ul>'#10 +
      '<p>{{ lines|length }} item{{ lines|pluralize }}, {{ total|floatformat:"2g" }} in all.</p>'#10 +
      '{% if note %}{{ note|markdown }}{% endif %}{% endblock %}';

  Line =
      '<li class="{{ parity }}">{{ line.name }}' +
      '{% if line.count > 1 %} x {{ line.count }}{% endif %}: {{ line.price|floatformat:2 }}</li>';

  // Not HTML: nothing is escaped
  Mail =
      '{% autoescape off %}Dear {{ customer }},'#10 +
      #10 +
      'we received your order {{ number }} on {{ ordered|date:"l, F jS" }}:'#10 +
      '{% for line in lines %}'#10 +
      '  {{ forloop.counter }}. {{ line.name|truncatechars:20 }} ({{ line.count }})' +
      '{% endfor %}'#10 +
      #10 +
      'Total: {{ total|floatformat:"2g" }}'#10 +
      '{% endautoescape %}';

function TOrderLine.Total: Currency;
begin
  Result := Price * Count;
end;

constructor TOrder.Create;
begin
  FLines := TList<TOrderLine>.Create;
end;

destructor TOrder.Destroy;
begin
  FLines.Free;
  inherited;
end;

procedure TOrder.Add(const Name: string; Count: Integer; Price: Currency);
begin
  var L := Default(TOrderLine);
  L.Name := Name;
  L.Count := Count;
  L.Price := Price;
  FLines.Add(L);
end;

function TOrder.GetTotal: Currency;
begin
  Result := 0;
  for var L in FLines do
    Result := Result + L.Total;
end;

begin
  var Loader := TTemplateMemoryLoader.Create;
  Loader.Add('layout.html', Layout).Add('order.html', Page).Add('line.html', Line);
  Loader.Add('order.txt', Mail);

  var Engine := TTemplateEngine.Create([Loader]);
  Engine.RegisterFilter(
    'badge',
    function(const Value: TValue): TValue
    begin
      // The result is HTML, so the text in it is escaped here
      Result := TTemplate.MarkSafe(
        '<b class="badge">' + TTemplate.EscapeHtml(TTemplate.ToText(Value)) + '</b>'
      );
    end
  );

  var Order := TOrder.Create;
  try
    Order.Number := 1042;
    Order.Customer := 'Ann & Bob';
    Order.Ordered := EncodeDate(2026, 12, 23);
    Order.Note := 'Ring *twice* <please>';
    Order.Add('Sencha', 2, 1200);
    Order.Add('A teapot of cast iron from Nambu', 1, 8450.5);

    Write(Engine.Render('order.html', Order));
    WriteLn('----');
    Write(Engine.Render('order.txt', Order));
  finally
    Order.Free;
  end;

  // A mistake in a template is found when it is loaded, with its place
  try
    TTemplate.Parse('Hello'#10'{% for x in list %}{{ x|uper }}{% endfor %}');
  except
    on E: ETemplateSyntaxError do
      WriteLn(E.Message);
  end;
end.
