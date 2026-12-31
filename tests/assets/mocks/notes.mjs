import { http, HttpResponse, world } from 'ferrimock';

world.define({ types: { Note: { id: 'string', text: 'string' } }, counts: { Note: 0 } });
http.get('/notes/all', () => HttpResponse.json(world.list('Note').records));
http.post('/notes/new', async ({ request }) => HttpResponse.json(world.create('Note', await request.json()), { status: 201 }));
