"""Local relay smoke test only. Delay encrypted traffic without terminating TLS."""
import asyncio
import sys

# Each exchange crosses this proxy four times (two endpoint-to-relay legs).
async def forward(reader, writer):
    try:
        while chunk := await reader.read(16384):
            await asyncio.sleep(0.0375 + len(chunk) / 125000)
            writer.write(chunk)
            await writer.drain()
    except ConnectionError:
        pass
    finally:
        writer.close()


async def connect(reader, writer):
    upstream, target = await asyncio.open_connection("127.0.0.1", int(sys.argv[1]))
    await asyncio.gather(forward(reader, target), forward(upstream, writer))


async def main():
    async with await asyncio.start_server(connect, "127.0.0.1", 0) as server:
        print(server.sockets[0].getsockname()[1], flush=True)
        await server.serve_forever()


asyncio.run(main())
