program TemplatesInherit;

// `extends`, `block` and `include` (docs/spec/stdlib/Puy.Templates/README.md 3.4, 3.5).

uses
  Puy.Templates, System.SysUtils;

begin
  var L := TTemplateMemoryLoader.Create;
  L.Add('base', '<{% block title %}base{% endblock %}|{% block body %}[{% block inner %}in' +
      '{% endblock inner %}]{% endblock %}>');
  L.Add('mid', '{# a comment #}{% extends "base" %}ignored{% block title %}mid({{ block.super }})' +
      '{% endblock %}');
  L.Add('leaf', '{% extends "mid" %}{% block title %}leaf({{ block.super }}){% endblock %}' +
      '{% block inner %}{{ x }}{% endblock %}{% block unused %}no{% endblock %}');
  L.Add('nested', '{% extends "base" %}{% if none %}{% block title %}still{% endblock %}{% endif %}');
  L.Add('loop', '{% for i in l %}{% block item %}{{ i }}{{ block.super }}{% endblock %}{% endfor %}');
  L.Add('loop2', '{% extends "loop" %}{% block item %}<{{ block.super }}>{% endblock %}');
  L.Add('row', '[{{ i }}{{ x }}{% cycle "a" "b" %}]');
  L.Add('rows', '{% for i in l %}{% include "row" %}{% endfor %}');
  L.Add('only', '{% with y=1 %}{% include "vars" %}{% include "vars" with x=y only %}' +
      '{% include "vars" only %}{% include "vars" with x="<" z=2 %}{% endwith %}{{ z }}');
  L.Add('vars', '({{ x }}{{ y }}{{ z }})');
  // An included template has blocks of its own
  L.Add('page', '{% block title %}page{% endblock %} {% include "leaf" %}');
  L.Add('mail/a', '{% extends "./parts/base" %}{% block t %}{% include "../base" %}{% endblock %}');
  L.Add('mail/parts/base', 'M {% block t %}{% endblock %}');
  L.Add('dynamic', '{% extends parent %}{% block title %}{% include part|lower %}{% endblock %}');
  L.Add('off', '{% autoescape off %}{% include "vars" %}{% endautoescape %}');
  L.Add('tree', '{{ n.v }}{% for n in n.c %}({% include "tree" %}){% endfor %}');
  var E := TTemplateEngine.Create([L]);
  var Items: TArray<Integer> := [1, 2, 3];
  var Names: TArray<string> := ['base', 'mid', 'leaf', 'nested', 'loop', 'loop2', 'rows', 'only', 'page',
      'mail/a', 'dynamic', 'off'];
  for var Name in Names do
    WriteLn(Name, ': ', E.Render(Name, ['x', '<', 'l', Items, 'parent', 'base', 'part', 'VARS']));
  WriteLn(E.GetTemplate('mid').Name, ' ', E.Parse('{% include "./vars" %}', 'x').Render(['x', 1]));

  // `block` of the caller in an included template: its own blocks do not change what `super` is
  L.Add('outer', '{% block a %}[{% block b %}B{% endblock %}]{% endblock %}');
  L.Add('super', '{% block b %}mine{% endblock %}{{ block.super }}');
  WriteLn(E.Parse('{% extends "outer" %}{% block a %}{% include "super" %}{% endblock %}').Render);

  // The first loader that has the name wins
  var Theme := TTemplateMemoryLoader.Create.Add('vars', 'theme');
  WriteLn(TTemplateEngine.Create([Theme, L]).Render('only', []));

  // A template is read once until the cache is cleared
  L.Add('vars', 'new');
  WriteLn(E.Render('vars', []), ' ', E.GetTemplate('vars').Render);
  E.ClearCache;
  WriteLn(E.Render('vars', []));
end.
