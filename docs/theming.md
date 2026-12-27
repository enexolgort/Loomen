# Theming

LoomenDesigner draws its panels and nodes as frosted glass over whatever is behind them. A theme decides the colours, the glass and the sizes. It is one JSON file.

## Changing the look

Open the theme editor, choose a theme under **Start from**, and change anything. Every edit shows at once in the whole interface.

- **Save** writes the theme to your themes folder and makes it the active one.
- **Duplicate** gives the theme a new name, so that saving leaves the original alone.
- **Revert** goes back to the last saved version.
- **Bring back my edits** appears when you switch theme with unsaved changes.
- A warning lists text that is hard to read (WCAG contrast below 4.5). Text on glass is checked over the theme's gradient and over pure black and white images. Raising the glass opacity usually fixes it.

## Bundled themes

Tokyo Night (default), Lagoon Night, Ember Room, Orchid Dusk, Moss Terrarium, Rain Slate, Paper Lantern (light), Frost Morning (light), Beacon Contrast (high contrast, opaque panels).

## Where themes live

`$XDG_CONFIG_HOME/loomendesigner/themes/`, or `~/.config/loomendesigner/themes/` when that variable is not set. The editor shows the exact path. The name of the active theme is in `active-theme.txt`, one folder up.

Your theme replaces a bundled one with the same name. Delete your file to get the bundled one back. A file with an error is skipped, and the reason is printed in the terminal.

## Sharing a theme

Send the `.json` file. The other person either puts it in their themes folder and reopens the editor, or types its path under **Import a theme file** and presses **Save**.

## Writing one by hand

Every field is optional; a missing one takes the value from Tokyo Night. This is a complete theme:

```json
{ "name": "Night Swim", "accent": "#7ad0ff", "glow1": "#20508080", "radius": 18 }
```

Colours are `"#rrggbb"`, or `"#rrggbbaa"` with opacity. Numbers outside their range are brought back into it. Unknown fields are ignored, so check the spelling if one has no effect.

| Field | Meaning |
|---|---|
| `name` | Name in the list, up to 64 characters. Without it, the file name is used |
| `dark` | `true` or `false`: which base style the interface starts from, and how deep shadows are |
| `background`, `background2` | Backdrop gradient, top left to bottom right |
| `glow1`, `glow2` | Two soft lights in the backdrop; opacity sets their strength |
| `grid` | Grid of the node canvas |
| `panel` | Tint laid over the glass of panels |
| `panel_border` | Thin outline of panels and widgets |
| `highlight` | Light on the top edge of the glass |
| `widget`, `widget_hover`, `widget_active` | Buttons and fields: at rest, hovered, pressed |
| `accent`, `accent_text` | Emphasis and selected nodes, and text placed on that colour |
| `selection` | Selected text and items, and the filled part of sliders |
| `text`, `text_dim` | Main and secondary text |
| `error`, `warning`, `success` | Messages; `error` also outlines failing nodes |
| `wire` | Connections between nodes |
| `node`, `node_border`, `node_title` | Node tint, outline and title |
| `family_image`, `family_signal`, `family_mesh`, `family_data`, `family_material`, `family_component` | Colour of each operator family |

| Number | Range | Default | Meaning |
|---|---|---|---|
| `glass_opacity` | 0 to 1 | 0.8 | How much the tint hides what is behind; 1 is opaque |
| `blur` | 0 to 1 | 0.6 | How blurred the image behind the glass is |
| `sheen` | 0 to 1 | 0.5 | Strength of the light on the top edge |
| `shadow` | 0 to 1 | 0.55 | Strength of drop shadows |
| `radius` | 0 to 28 | 12 | Corner radius |
| `spacing` | 2 to 16 | 7 | Space between and inside widgets |
| `font_size` | 9 to 24 | 13.5 | Body text; other sizes follow it |
| `wire_width` | 0.5 to 8 | 2 | Thickness of connections |
