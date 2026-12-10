import assert from 'node:assert/strict';

export async function checkDraftAutoGrow(page, selector) {
  async function measure(text) {
    await page.focus(selector);
    await page.$eval(selector, node => node.select());
    await page.keyboard.sendCharacter(text);
    assert.equal(await page.$eval(selector, node => node.value), text);
    return page.$eval(selector, node => ({
      height: node.offsetHeight,
      overflow: node.scrollHeight - node.clientHeight,
    }));
  }
  const one = await measure('1');
  const three = await measure('1\n2\n3');
  const four = await measure('1\n2\n3\n4');
  const five = await measure('1\n2\n3\n4\n5');
  assert.ok(one.height < three.height && three.height < four.height, JSON.stringify({ one, three, four }));
  assert.ok(four.overflow <= 1 && five.overflow > 1 && five.height === four.height, JSON.stringify({ four, five }));
  const wrapped = await measure('自动折行'.repeat(300));
  assert.ok(wrapped.height === four.height && wrapped.overflow > 1, JSON.stringify(wrapped));
  assert.deepEqual(await measure('短'), one);
  await page.$eval(selector, node => node.select());
  await page.keyboard.press('Backspace');
  assert.equal(await page.$eval(selector, node => node.value), '');
}
