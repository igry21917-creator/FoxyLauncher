-- Run once in Supabase SQL Editor. Enable Auth > Anonymous Sign-Ins.
create table public.foxy_players (
 owner uuid primary key references auth.users on delete cascade,
 friend_id uuid unique not null,
 tag text not null check (tag ~ '^[A-Za-z0-9_]{3,16}#[0-9]{4}$'),
 game jsonb, seen timestamptz not null default now(), last_request timestamptz
);
create unique index foxy_tag on public.foxy_players(lower(tag));
create table public.foxy_links (
 sender uuid references public.foxy_players on delete cascade,
 recipient uuid references public.foxy_players on delete cascade,
 accepted boolean not null default false,
 check(sender <> recipient), primary key(sender,recipient)
);
create index foxy_incoming on public.foxy_links(recipient);
create unique index foxy_pair on public.foxy_links(least(sender,recipient),greatest(sender,recipient));
create table public.foxy_invites (
 sender uuid references public.foxy_players on delete cascade,
 recipient uuid references public.foxy_players on delete cascade,
 sent timestamptz not null, address text not null, primary key(sender,recipient)
);
create index foxy_invites_recipient on public.foxy_invites(recipient);
create table public.foxy_signal (recipient uuid primary key references auth.users on delete cascade, changed timestamptz);
alter table public.foxy_players enable row level security;
alter table public.foxy_links enable row level security;
alter table public.foxy_invites enable row level security;
alter table public.foxy_signal enable row level security;
revoke all on public.foxy_players, public.foxy_links, public.foxy_invites, public.foxy_signal from public, anon, authenticated;
grant select on public.foxy_signal to authenticated;
create policy own_signal on public.foxy_signal for select to authenticated using (recipient = (select auth.uid()));
alter publication supabase_realtime add table public.foxy_signal;

-- Keep this schema out of the Data API. Clients have no schema lookup rights.
create schema if not exists foxy_private;
revoke all on schema foxy_private from public, anon, authenticated;

create or replace function foxy_private.foxy_sync(fid uuid, code text, playing jsonb, action text, target text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
 me uuid := auth.uid();
 peer uuid;
 stamp timestamptz := now();
 old_address text;
 notify_all boolean;
begin
 playing := nullif(playing, 'null'::jsonb);
 if me is null or fid is null or code is null or code !~ '^[A-Za-z0-9_]{3,16}#[0-9]{4}$'
    or action is null or action not in ('sync','request','accept','reject','cancel','invite','remove')
    or (action <> 'sync' and (target is null or target !~ '^[A-Za-z0-9_]{3,16}#[0-9]{4}$'))
    or (playing is not null and (jsonb_typeof(playing) <> 'object' or octet_length(playing::text) > 2048 or exists (
        select from unnest(array['version','loader','build','pack','instance','address']) k
        where jsonb_typeof(playing->k) is distinct from 'string'
    ))) then raise exception 'invalid'; end if;

 -- Allowlisted keys only. In particular never relay a visited server's address.
 if playing is not null then
    playing := jsonb_build_object('version',playing->>'version','loader',playing->>'loader',
      'build',playing->>'build','pack',playing->>'pack','instance',playing->>'instance',
      'address',playing->>'address');
 end if;
 perform pg_advisory_xact_lock(hashtextextended(me::text,0));
 select p.tag <> code or p.game is distinct from playing or p.seen < stamp - interval '75 seconds',
        p.game->>'address'
 into notify_all, old_address from public.foxy_players p where p.owner=me;
 insert into public.foxy_players(owner,friend_id,tag,game) values(me,fid,code,playing)
 on conflict(owner) do update set tag=excluded.tag, game=excluded.game, seen=stamp;

 delete from public.foxy_invites i where i.sender=me and (
    old_address is distinct from (playing->>'address') or i.sent <= stamp - interval '5 minutes'
 );
 if action <> 'sync' then
   select p.owner into peer from public.foxy_players p where lower(p.tag)=lower(target);
   if peer is null or peer=me then raise exception 'unknown player'; end if;
   -- Serialize edits by both ends of the same relationship.
   perform pg_advisory_xact_lock(hashtextextended(least(me,peer)::text || greatest(me,peer)::text,1));
   if action='request' then
     if exists (select from public.foxy_players p
         where p.owner=me and p.last_request > stamp - interval '10 seconds')
        or (select count(*) from public.foxy_links l where me in (l.sender,l.recipient)) >= 100
        or (select count(*) from public.foxy_links l
            where l.sender=me and not l.accepted) >= 20
        or (select count(*) from public.foxy_links l
            where l.recipient=peer and not l.accepted) >= 20 then
       raise exception 'request limit reached';
     end if;
     insert into public.foxy_links(sender,recipient) values(me,peer);
     update public.foxy_players p set last_request=stamp where p.owner=me;
   elsif action='accept' then
     update public.foxy_links l set accepted=true where l.sender=peer and l.recipient=me and not l.accepted;
     if not found then raise exception 'missing request'; end if;
   elsif action='reject' then
     delete from public.foxy_links l where l.sender=peer and l.recipient=me and not l.accepted;
   elsif action='cancel' then
     delete from public.foxy_links l where l.sender=me and l.recipient=peer and not l.accepted;
     if not found then raise exception 'missing outgoing request'; end if;
   elsif action='remove' then
     delete from public.foxy_links l where l.accepted and (l.sender,l.recipient) in ((me,peer),(peer,me));
     if not found then raise exception 'friend not found'; end if;
     delete from public.foxy_invites i where (i.sender,i.recipient) in ((me,peer),(peer,me));
   elsif action='invite' and playing->>'address' <> '' and exists(
     select 1 from public.foxy_links l where l.accepted and (l.sender,l.recipient) in ((me,peer),(peer,me))
   ) then
     -- 'v2' is a format marker, not the actual network address.
     insert into public.foxy_invites as i(sender,recipient,sent,address) values(me,peer,stamp,'v2')
     on conflict(sender,recipient) do update set sent=excluded.sent,address=excluded.address
     where i.sent <= stamp - interval '30 seconds';
     if not found then raise exception 'invite cooldown'; end if;
   else raise exception 'invalid action';
   end if;
 end if;
 insert into public.foxy_signal
 select id,stamp from (
   select peer as id where peer is not null
   union select case when l.sender=me then l.recipient else l.sender end
   from public.foxy_links l where notify_all and l.accepted and me in (l.sender,l.recipient)
 ) recipients order by id on conflict(recipient) do update set changed=excluded.changed;

 return coalesce((select jsonb_agg(jsonb_build_object(
   'tag',p.tag,'friend_id',p.friend_id,
   'relation',case when l.accepted then 'friend' when l.sender=me then 'out' else 'in' end,
   'status',case when not l.accepted or p.seen < stamp - interval '75 seconds' then 'offline'
                 when p.game is null then 'online' else 'in_game' end,
   'game',case when l.accepted and p.seen >= stamp - interval '75 seconds' and p.game is not null then
     jsonb_build_object('version',p.game->>'version','loader',p.game->>'loader',
       'build',p.game->>'build','pack',p.game->>'pack','instance',p.game->>'instance',
       'address',case when i.sent is not null then coalesce(p.game->>'address','') else '' end) end,
   'invite',i.sent
 ) order by p.tag) from public.foxy_links l
 join public.foxy_players p on p.owner=case when l.sender=me then l.recipient else l.sender end
 left join public.foxy_invites i on i.sender=p.owner and i.recipient=me and l.accepted
   and i.address='v2' and i.sent > stamp - interval '5 minutes' and p.seen >= stamp - interval '75 seconds'
   and coalesce(p.game->>'address','') <> ''
 where me in (l.sender,l.recipient)), '[]'::jsonb);
end $$;
revoke all on function foxy_private.foxy_sync(uuid,text,jsonb,text,text) from public,anon;
grant execute on function foxy_private.foxy_sync(uuid,text,jsonb,text,text) to authenticated;

-- SQL RETURN binds the private function at definition time, without granting USAGE.
create or replace function public.foxy_sync(fid uuid, code text, playing jsonb, action text, target text)
returns jsonb language sql security invoker set search_path = ''
return foxy_private.foxy_sync(fid, code, playing, action, target);
revoke all on function public.foxy_sync(uuid,text,jsonb,text,text) from public,anon;
grant execute on function public.foxy_sync(uuid,text,jsonb,text,text) to authenticated;
