/** The names that are there, as one `class`. */
export const classes = (...names: (string | false | undefined)[]) => names.filter(Boolean).join(' ');
